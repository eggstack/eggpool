# Provider Roster Milestone 004 — Bundled defaults for Meta Model API, Moonshot AI, and Z.ai

Status: implemented

Repository baseline: `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`

Source roadmap:

- `plans/subsystems/provider-roster-roadmap.md#milestone-004--bundled-defaults-for-meta-model-api-moonshot-ai-and-zai`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative`
- `plans/000-long-term-specification.md#4-protocol-and-compatibility`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
- `plans/002-long-term-roadmap.md#phase-1--transport-and-admission-hardening-sustaining`

Applicable ADRs:

- None required. The bundled roster is reviewed bootstrap metadata; this milestone adds three entries and moves their existing registration points. It adds no runtime owner, durable dependency, authentication semantics, generation boundary, or public compatibility contract.

Primary class: capability

## 1. Objective

Add three new bundled provider profiles — `meta` (Meta Model API), `moonshot` (Moonshot AI / Kimi), and `zai` (Z.ai / GLM) — so each is an EggPool default: selectable in `eggpool connect`, offered in the console and member provider pickers, published in the operator roster, and configured by provider id. All three carry multiple protocol surfaces in first-party documentation, so they qualify under the roster's nontrivial-contract criterion.

## 2. Why this milestone is ready

- No hard dependency. The shared provider-profile contract is closed and stable; the roster asset, its readers, the id pin, the hash lock, and the published roster already exist.
- First-party documentation reviewed 2026-12-30 supplies the base URLs and surface families for each provider; the one remaining per-surface auth/header/discovery review is bounded and recorded as work package A.
- No live credential or provider account is required to land a roster entry; status remains conservative where a fact is unconfirmed.
- Soft dependencies: `provider roster M001` (same asset, id pin, operations-test presence list, and manifest lock), `provider roster M002` (published-roster format, example-only table and guard), and `provider roster M003` (same asset and registration points). These are file-sharing edges, not hard blockers; integrate and re-run the guards after rebase.

## 3. Current implementation evidence

- The bundled roster asset has 23 profiles; `moonshot` and `zai` exist only as commented example-only blocks in `rust/config.example.toml`, and `meta` exists nowhere. None is in `docs/providers.md`, `eggpool connect list`, or either picker.
- Registration points that move with a bundled entry:
  - `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml` — the single editable roster asset;
  - `rust/crates/eggpool-provider-profile/tests/contract.rs` — exact pinned provider id set;
  - `rust/tests/operations_o004.rs` — bundled-template presence list and exact composed URL assertions;
  - `rust/assets/runtime-manifest.json` — `provider-templates` hash and `configuration-template` hash for the edited example;
  - `docs/providers.md` — the published operator roster;
  - `rust/config.example.toml` — popular-provider defaults blocks.
- First-party facts reviewed 2026-12-30 (work package A records the source, date, and disposition per fact):
  - **Meta Model API**: base `https://api.meta.ai/v1`; OpenAI Responses `/responses`, OpenAI Chat Completions `/chat/completions`, and Anthropic Messages `/messages` all under that base; bearer-token auth across the three formats. Sources: <https://dev.meta.ai/docs/api-reference> and <https://dev.meta.ai/docs/protocols>.
  - **Moonshot AI / Kimi**: origin `https://api.moonshot.ai`; OpenAI Chat Completions base `/v1` with `/chat/completions`, OpenAI Responses base `/v1` with `/responses`, Anthropic Messages base `/anthropic` with endpoint `/anthropic/v1/messages`. Sources: <https://platform.kimi.ai/docs/api/overview> and <https://platform.kimi.ai/docs/api/messages>.
  - **Z.ai / GLM**: origin `https://api.z.ai`; general OpenAI Chat Completions base `/api/paas/v4` with `/api/paas/v4/chat/completions`, OpenAI Responses `/api/v1` with `/api/v1/responses`, Anthropic Message Protocol `/api/anthropic` with `/api/anthropic/v1/messages`. The GLM Coding Plan chat base `/api/coding/paas/v4` is a distinct key/plan variant and is out of scope for this default entry. Sources: <https://docs.z.ai/api-reference/introduction>, <https://docs.z.ai/guides/llm/glm-5.3>, and <https://docs.z.ai/devpack/tool/claude>.
- The profile contract requires every surface URL to compose under one `base_url` and supports per-surface auth and static headers, so the origin base URL plus full surface paths is the admissible shape for Moonshot and Z.ai. `meta` can use `https://api.meta.ai/v1` directly because all its known surfaces share that base.
- Model discovery and probe-model facts are not yet settled for all three: confirm whether each first-party source documents a model-listing endpoint and names an exact probe model; otherwise declare no probe model, use `require_models = false`, and let the conventional discovery default apply only if confirmed. Never infer a probe model from a marketing name.

## 4. Invariants that must not regress

- One editable roster asset. No second copy of provider facts.
- Existing provider ids, base URLs, statuses, protocols, and ordering stay byte-identical; no existing entry is edited.
- New ids are stable: `meta`, `moonshot`, `zai`; `moonshot` and `zai` match the ids already used by the example blocks so an operator's hand-written block keeps a valid shape.
- Every base URL is absolute `http(s)` without a trailing slash; every declared surface path is absolute with `{model}` as the only possible placeholder; every composed URL starts with its base URL and contains no duplicated version segment.
- A declared surface, auth header, static header, path, or discovery endpoint must have first-party evidence; an unknown fact stays unknown. Auth modes stay within the contract's `bearer`, `api_key`, `raw_authorization`, `none` vocabulary and the runtime template validation's accepted set.
- No credential material, secret reference, prompt, raw body, or cache key enters the asset, examples, tests, or docs.
- No `model_wire` hint, `static_models` seed, capability claim, or `recommended = true` flag is added without the review's evidence; new entries start `recommended = false`.
- No runtime, schema, migration, configuration leaf, routing, quota, health, retry, transport, wire codec, catalog, or public HTTP surface changes.
- No live provider traffic, credentialed probe, or CI network call.

## 5. Scope

### In scope

- Bounded first-party evidence review for the three providers: base URL, auth shape per surface, protocol families and exact paths, discovery endpoint, model-id style, and probe-model availability, with source and review date recorded.
- Three new entries in the roster asset, one per provider, with the confirmed connection facts only.
- Their registration points: pinned id set, presence list, exact composed URL assertions, manifest re-lock, published roster rows, and example configuration blocks.
- Updating the roadmap's current-state roster count and the registry/roadmap milestone links.
- A closure record with the evidence matrix and verification commands actually run.

### Explicitly out of scope

- Editing any existing provider entry, including statuses, notes, protocols, probes, or capabilities.
- Adding a fourth provider, a regional variant (including Meta/Z.ai/Moonshot variants), or a GLM Coding Plan entry.
- Any provider SDK, new upstream protocol, runtime code, configuration schema, migration, store, public route, or wire-kernel change.
- Any live probe, credential, provider account, or CI network call.
- Editing canonical long-term documents or accepted ADRs.

## 6. Required production changes

### 6.1 `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml`

Add the three entries after their fact review. Target connection-shape values (gated by work package A; record dispositions for every unconfirmed fact):

```toml
[providers.meta]
# Meta Model API — direct OpenAI-compatible and Anthropic-compatible surfaces.
id = "meta"
base_url = "https://api.meta.ai/v1"
protocols = ["openai", "anthropic"]
display_name = "Meta Model API"
status = "unverified"
category = "direct"
region = "global"
recommended = false
notes = "Meta Model API; bearer auth across Responses, Chat Completions, and Messages"

[providers.meta.auth]
mode = "bearer"

[providers.meta.wire_surfaces.openai_chat_completions]
path_template = "/chat/completions"
priority = 100

[providers.meta.wire_surfaces.openai_responses]
path_template = "/responses"
priority = 90

[providers.meta.wire_surfaces.anthropic_messages]
path_template = "/messages"
priority = 100
```

```toml
[providers.moonshot]
# Moonshot AI / Kimi — OpenAI and Anthropic surfaces share the origin base.
id = "moonshot"
base_url = "https://api.moonshot.ai"
protocols = ["openai", "anthropic"]
display_name = "Moonshot AI"
status = "unverified"
category = "direct"
region = "global"
recommended = false
notes = "Kimi API; OpenAI Chat/Responses and Anthropic Messages surfaces"

[providers.moonshot.wire_surfaces.openai_chat_completions]
path_template = "/v1/chat/completions"
priority = 100

[providers.moonshot.wire_surfaces.openai_responses]
path_template = "/v1/responses"
priority = 90

[providers.moonshot.wire_surfaces.anthropic_messages]
path_template = "/anthropic/v1/messages"
priority = 100
```

```toml
[providers.zai]
# Z.ai / GLM — general API surfaces; the GLM Coding Plan base is a separate variant.
id = "zai"
base_url = "https://api.z.ai"
protocols = ["openai", "anthropic"]
display_name = "Z.ai"
status = "unverified"
category = "direct"
region = "global"
recommended = false
notes = "GLM general API; OpenAI Chat/Responses and Anthropic Messages surfaces"

[providers.zai.wire_surfaces.openai_chat_completions]
path_template = "/api/paas/v4/chat/completions"
priority = 100

[providers.zai.wire_surfaces.openai_responses]
path_template = "/api/v1/responses"
priority = 90

[providers.zai.wire_surfaces.anthropic_messages]
path_template = "/api/anthropic/v1/messages"
priority = 100
```

The blocks above are connection-shape targets, not a substitute for the review:

- Add the confirmed per-surface auth and static headers (for example an Anthropic surface's credential header and version header) only when first-party docs state them; do not copy a bearer assumption onto an Anthropic surface without evidence.
- Add `models_endpoint` only if first-party documentation confirms the method and path; otherwise leave it to the conventional default and record the gap. Set `verify.probe_model` only if a first-party source names an exact API model id; otherwise omit it and set `require_models = false`.
- Set `status = "verified"` only if the review confirms the base URL, auth shape, and discovery endpoint for every declared protocol; otherwise keep `unverified`. Do not use `experimental` for these new entries.
- Set `region` only when first-party documentation names a region; never infer it from the brand's country of origin. `recommended = false` for all three.
- No `model_wire` entries and no `static_models` rows.

### 6.2 Registration points

- `rust/crates/eggpool-provider-profile/tests/contract.rs`: extend the exact pinned id set with `meta`, `moonshot`, and `zai`; the generic validation and parity assertions must cover the new entries.
- `rust/tests/operations_o004.rs`: extend the bundled-template presence list and add a focused test asserting, per new provider, the exact base URL, auth mode, every composed surface URL, and the absence of a duplicated version segment.
- `rust/assets/runtime-manifest.json`: re-lock `provider-templates` after the asset edit and `configuration-template` after `rust/config.example.toml` changes.

### 6.3 `docs/providers.md` and `rust/config.example.toml`

- Add one published roster row per new provider with the same columns as every existing row (provider, id, base URL, protocols, auth, API key env name); group each row under the section matching its asset status.
- Because `moonshot` and `zai` were previously example-only, move them out of the example-only table (established by `provider roster M002`) into their status section, and add `meta` there as well.
- Add a commented `meta` block to the popular-provider defaults and update the `moonshot` and `zai` blocks so their ids, base URLs, protocols, and surface shape agree with the bundled entries. Keep them commented configuration-shape examples with placeholder credentials and no duplicated probe/discovery facts.
- Update the roadmap's current-state provider count to the post-change number (it is 23 at baseline; apply whatever prior roster milestones have landed before counting) and update any `architecture/deep-dive-providers.md` roster statement if it repeats a count or roster list.

## 7. Ordered work packages

### Work package A — First-party evidence review for the three providers

Intent: settle every externally mutable fact before any entry is written, so no entry is a guess.

Required changes: no production change. Review each provider's own documentation and record: canonical base URL; authentication shape and header names per surface; required static headers; model-listing method/path and whether discovery is required; protocol families and exact per-surface paths; model-id style; exact probe model if one is named. Record source and review date. Where a fact is unavailable or contradictory, leave it out and record the gap.

Acceptance evidence: a per-provider matrix in the closure record with source, review date, fact, value, and disposition; every asset value traces to a row.

### Work package B — Add the three roster entries

Intent: land the entries in the single editable roster asset.

Required changes: section 6.1 only.

Acceptance evidence: the asset parses and every profile validates through the shared contract; each new id is present; composed URLs are the reviewed ones.

### Work package C — Registration: id pin, presence list, and hash lock

Intent: keep the roster's identity and its hash lock in step.

Required changes: section 6.2.

Acceptance evidence: the pinned id-set test passes with the three new ids; the manifest test passes with re-locked hashes; the canonical-versus-projected parity test covers the new entries without a difference.

### Work package D — Publication and example blocks

Intent: make the new defaults discoverable everywhere a bundled provider appears, and leave no stale example-only claim behind.

Required changes: section 6.3.

Acceptance evidence: the published roster lists each new id in its status section; the example-only table no longer contains `moonshot` or `zai`; the example configuration blocks agree with the bundled entries; the publication guard from `provider roster M002` (if landed) passes.

### Work package E — Focused regression and full verification

Intent: make each new entry's composed upstream URLs observable and verify the change without live traffic.

Required changes: the focused test from section 6.2, then the verification commands in section 11.

Acceptance evidence: exact composed URLs are asserted per new provider; the closure record lists commands actually run.

### Work package F — Planning state

Intent: keep the registry and roadmap truthful.

Required changes: update the roadmap milestone status and current-state count, and the registry rows, when the milestone moves through implementation and closure.

Acceptance evidence: registry and roadmap links resolve; planning guards pass.

## 8. Failure, cancellation, restart, contention semantics

- The roster asset is embedded at compile time; a rebuilt binary carries the new entries and a stale binary keeps the previous roster. No runtime reload path is added.
- A stale runtime-manifest hash fails the manifest test rather than shipping silently.
- A half-written asset cannot publish: the change set lands the asset, id pin, and hash lock together, and the id-set test fails on an entry without the pin.
- Existing instances are unaffected until an operator adds a provider block for one of the new ids; no configuration is rewritten, and provider blocks are already classified `Live` by the existing reload policy, so no reload key or classification changes.
- The connect wizard's existing mutation path classifies the transition before an atomic replace; a failed wizard run leaves the previous configuration intact. No new mutation path is added.
- No concurrency, cancellation, or contention surface is touched.

## 9. Compatibility and migration

- No migration, schema, configuration leaf, or runtime behavior change.
- Existing provider ids and entries are unchanged. `moonshot` and `zai` keep their ids and gain bundled defaults; an operator who hand-wrote either block keeps a valid block shape where its base URL and protocol family match the reviewed entry, and any differing operator block remains valid as its own configuration.
- Adding a new id does not affect an existing configuration: a provider id absent from the roster is an ordinary operator-configured provider block, and that stays true.
- The manifest hash changes for the roster asset and the edited example; it records content hashes, not a compatibility surface.
- The published roster grows by three rows; no published field name or shape changes.

## 10. Required tests

- `rust/crates/eggpool-provider-profile/tests/contract.rs` — pinned id set includes the three new ids; generic validation covers them; the parity projection agrees with the canonical document.
- `rust/tests/operations_o004.rs` — presence list includes the three ids; focused exact base URL, auth mode, and composed URL assertions; no duplicated version segment.
- `rust/tests/build_manifest.rs` — re-locked provider-templates and configuration-template hashes match the committed bytes.
- `rust/tests/cli_contract.rs` — CLI surface unchanged; `eggpool connect list` still prints the bundled roster.
- `tests/tooling/test_provider_roster_publication.py` (if M002 has landed) — asset/docs/example agreement, including the moved example-only rows.
- `tests/tooling/test_milestone_identifiers.py` and `tests/tooling/test_plan_status_consistency.py` — planning state.
- No provider network request, credential, or probe is involved.

## 11. Required verification commands

Focused first:

```bash
cargo test --manifest-path rust/Cargo.toml -p eggpool-provider-profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o004 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test cli_contract -- --test-threads=1
```

Then the full gate:

```bash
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
git diff --check
```

Rust tests run serial (`--test-threads=1`); the closure record lists exactly which commands ran.

## 12. Documentation updates

- `docs/providers.md` — three roster rows in the matching status section; move `moonshot` and `zai` out of the example-only table; keep all existing columns and anchors.
- `rust/config.example.toml` — add the `meta` block; update the `moonshot` and `zai` blocks to match the bundled entries.
- `architecture/deep-dive-providers.md` — only if it repeats a roster count or list; update it truthfully.
- `plans/subsystems/provider-roster-roadmap.md` and `plans/registry.md` — current-state count, milestone status, and closure links.
- No release README or changelog change unless the repository's release-doc validator requires one; do not edit canonical docs or ADRs.

## 13. Acceptance criteria

- `meta`, `moonshot`, and `zai` are in the bundled asset, the pinned id set, the published roster, and `eggpool connect list`/the provider pickers, and each validates through the shared contract.
- Each entry carries a first-party disposition for its base URL, authentication shape per surface, and discovery endpoint, with source and review date in the closure record.
- The exact composed surface URLs for each new entry are asserted, and no composed URL contains a duplicated version segment.
- The runtime-manifest hashes for the roster asset and edited example match committed bytes.
- The published roster and example blocks agree with the asset; the example-only set contains neither `moonshot` nor `zai`.
- Every existing provider's facts, id, status, and ordering are unchanged.
- No runtime, schema, configuration leaf, migration, public API, routing, quota, health, retry, transport, or catalog behavior changed.
- The verification commands in section 11 pass; the closure record documents the commands actually run.

## 14. Stop conditions

Stop and report rather than improvise when:

- A provider's first-party documentation is unavailable, contradictory, or does not confirm a base URL, auth shape, surface path, or discovery endpoint; omit that fact and record the gap rather than guessing.
- Confirming a fact would require a credential, live probe, or provider account; such a fact is out of scope.
- An entry would need a configuration leaf, migration, durable store, public API change, new runtime owner, new protocol family, or wire-kernel change; that is a separately scoped plan.
- The shared contract would have to change to admit an entry; stop and register that change with the contract owner.
- A change to an existing provider's facts is needed; that is not this milestone.
- The scope expands into routing, quota, health, retries, transport, or catalog refresh.

## 15. Closure evidence required

Create `plans/closure/provider-roster/004-status.md` containing:

- the implementation commit(s);
- a requirement-to-evidence matrix for every acceptance criterion;
- the per-provider first-party evidence matrix: source, review date, fact, value, disposition, and every unconfirmed fact's disposition;
- the commands run and results, labelled local or CI truth;
- invariant/security/compatibility review: one asset, no credential material, stable existing ids, exact path composition, conservative hints, unchanged runtime/catalog/public surfaces, re-locked hashes;
- docs/ops evidence: roster rows, example blocks, roadmap count, and example-only table changes;
- unresolved findings with severities and dispositions;
- the closure disposition and registry/roadmap updates, including the unblock audit.

## 16. Handoff notes

- Baseline is `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7` on `feat/auto-20261227-6c81a78f`; confirm the tree is current before editing.
- Do not edit the other bundled providers; their facts are out of scope.
- The asset and example configuration are pinned by the runtime manifest; re-lock both hashes in the same change set.
- Coordinate with `provider roster M001`, `provider roster M002`, and `provider roster M003` if they land first because the same asset, tests, and publication files are shared.
- Rust tests are serial (`--test-threads=1`).
