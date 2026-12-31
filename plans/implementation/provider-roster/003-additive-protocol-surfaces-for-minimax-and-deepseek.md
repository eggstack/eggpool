# Provider Roster Milestone 003 — Additive protocol surfaces for MiniMax and DeepSeek

Status: implemented

Repository baseline: `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`

Source roadmap:

- `plans/subsystems/provider-roster-roadmap.md#milestone-003--additive-protocol-surfaces-for-minimax-and-deepseek`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative`
- `plans/000-long-term-specification.md#4-protocol-and-compatibility`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
- `plans/002-long-term-roadmap.md#phase-1--transport-and-admission-hardening-sustaining`

Applicable ADRs:

- None required. This milestone adds declared surfaces to two existing bundled profiles using the closed provider-profile contract. It adds no new provider id, runtime owner, durable dependency, authentication semantics, generation boundary, or public compatibility contract.

Primary class: capability

## 1. Objective

Complete the bundled `minimax` and `deepseek` profiles so the protocol surfaces each provider currently documents are selectable through the existing provider ids, without changing those ids or breaking any previously composed surface URL.

Target compositions:

- `minimax`: keep the Anthropic Messages endpoint `https://api.minimax.io/anthropic/v1/messages`; add OpenAI Chat Completions `https://api.minimax.io/v1/chat/completions` and OpenAI Responses `https://api.minimax.io/v1/responses`; discovery moves to the documented `https://api.minimax.io/v1/models`.
- `deepseek`: keep the OpenAI Chat Completions endpoint `https://api.deepseek.com/chat/completions` and discovery `https://api.deepseek.com/models`; add Anthropic Messages `https://api.deepseek.com/anthropic/v1/messages`.

## 2. Why this milestone is ready

- No hard dependency. The shared provider-profile contract is closed and stable; `ProviderWireSurfaceProfile` already supports per-surface paths, auth overrides, and static headers, and the runtime consumes the same canonical document.
- The two providers' current first-party documentation names the surfaces and endpoint families above (reviewed 2026-12-30); no credential or live probe is required for the endpoint facts.
- The change is data-only plus its registration tests and documentation. It adds no runtime code, schema, migration, configuration leaf, or wire-kernel change.
- Soft dependencies: `provider roster M001` (same asset, id pin, operations test list, and manifest lock) and `provider roster M002` (published roster/example format and publication guard). Both are file-sharing edges; this milestone is independently executable against the stable contract and must re-run the guards after rebase.

## 3. Current implementation evidence

- `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml` `[providers.minimax]` declares `base_url = "https://api.minimax.io/anthropic"`, `protocols = ["anthropic"]`, legacy `anthropic_path = "/v1/messages"`, `models_method = "GET"`, `models_path = "/v1/models"`, auth `api_key` with header `x-api-key`, and an `anthropic-version = "2023-06-01"` static header. With that base URL, the messages surface composes correctly, but discovery composes as `https://api.minimax.io/anthropic/v1/models`. The profile has no OpenAI protocol or wire surface.
- MiniMax's current first-party documentation describes three request formats: Anthropic Messages (base `https://api.minimax.io/anthropic`), OpenAI Chat Completions and OpenAI Responses (base `https://api.minimax.io/v1`), and live model discovery at `GET /v1/models`. The OpenAI surface uses `Authorization: Bearer`. The optional US host `api-us.minimax.io` is a regional variant and is out of scope. Sources: <https://platform.minimax.io/docs/guides/text-generation> and <https://platform.minimax.io/docs/api-reference/text-chat-openai>.
- `[providers.deepseek]` declares `base_url = "https://api.deepseek.com"`, `protocols = ["openai"]`, no explicit wire surfaces, no explicit path overrides, auth `bearer`. Its derived OpenAI Chat Completions URL is `https://api.deepseek.com/chat/completions` and its discovery URL is `https://api.deepseek.com/models`. It has no Anthropic protocol or surface.
- DeepSeek's current first-party documentation documents both OpenAI and Anthropic formats (`base_url = https://api.deepseek.com/anthropic`) and the Messages API at `POST /anthropic/v1/messages`. Its Claude Code integration uses `ANTHROPIC_BASE_URL=https://api.deepseek.com/anthropic` and `ANTHROPIC_AUTH_TOKEN` (Bearer). Exact static headers required on that surface must be confirmed from the same documentation; do not add an unconfirmed header. Sources: <https://api-docs.deepseek.com/guides/anthropic_api/> and <https://api-docs.deepseek.com/api/create-message/>.
- The shared contract requires every composed surface URL to start with the profile's `base_url` (`rust/crates/eggpool-provider-profile/tests/contract.rs` generic assertion), so a profile serving multiple roots must use the origin base URL and full surface paths.
- Existing pinned evidence that must move with the change:
  - `rust/crates/eggpool-provider-profile/tests/contract.rs::derived_surfaces_match_the_runtime_normalization_shape` asserts `minimax.wire_surfaces.is_empty()`, the `/v1/messages` path, and the exact composed messages URL.
  - `rust/tests/operations_o004.rs` contains exact base-URL and composed-URL rows for `minimax` and `deepseek` in its pinned endpoint test.
  - `rust/assets/runtime-manifest.json` pins the provider-templates asset hash; `rust/tests/build_manifest.rs` enforces the lock.
  - `rust/config.example.toml` and `docs/providers.md` contain comments and prose describing MiniMax as Anthropic-only and DeepSeek as OpenAI-only.

## 4. Invariants that must not regress

- Existing provider ids, display names, category, region, status, recommended flag, probe model, and model capability hints remain unchanged. No new provider id is introduced.
- No credential material enters the asset, example, tests, or docs.
- Every declared surface URL composes under the profile `base_url` with no duplicated version segment.
- The existing MiniMax Anthropic Messages composed URL stays `https://api.minimax.io/anthropic/v1/messages`.
- The existing DeepSeek OpenAI Chat Completions and discovery URLs stay `https://api.deepseek.com/chat/completions` and `https://api.deepseek.com/models`.
- A surface is declared only with first-party evidence for its path and credential-header shape; no guessed path, header, or model listing.
- No `model_wire` hint, `static_models` seed, probe model, or capability claim is added or changed.
- No runtime, schema, migration, configuration leaf, routing, quota, health, transport, wire codec, catalog, or public HTTP surface changes.
- One editable roster asset; no second copy of provider facts.

## 5. Scope

### In scope

- Update the two existing bundled profiles with explicit multi-surface declarations, using the origin base URL for MiniMax and the unchanged base URL for DeepSeek.
- Move MiniMax's Anthropic-only static header to the Anthropic surface where required so it is not sent on OpenAI requests; set per-surface auth to the documented shapes.
- Correct MiniMax's discovery composition to `https://api.minimax.io/v1/models` if first-party documentation confirms it (it currently names `GET /v1/models`).
- Update pinned contract/operations tests and add exact composed-URL assertions for every new and retained surface.
- Re-lock the provider-templates hash and the configuration-template hash if `rust/config.example.toml` is edited.
- Update `docs/providers.md` and the affected example blocks so they describe both protocol families and do not repeat the old single-surface claims; add a DeepSeek provider-specific note.
- Update roadmap/registry planning state and the closure record.

### Explicitly out of scope

- Adding a new provider id, a China MiniMax change, or the optional US MiniMax host.
- Changing model seeds, probe models, capability metadata, or model-to-wire hints.
- Any runtime, schema, configuration leaf, migration, wire codec, routing, quota, health, transport, or public surface change.
- Any live credentialed probe, provider account, or CI network call.
- Changing any other bundled profile's facts, or editing canonical long-term documents or accepted ADRs.

## 6. Required production changes

### 6.1 `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml`

For `minimax`:

- Change `base_url` to the origin `https://api.minimax.io`.
- Set `protocols = ["openai", "anthropic"]`.
- Declare explicit wire surfaces: `openai_chat_completions` at `/v1/chat/completions`, `openai_responses` at `/v1/responses` (if first-party docs confirm the path/auth), and `anthropic_messages` at `/anthropic/v1/messages`, with the priorities and per-surface auth/headers the documentation confirms. The Anthropic surface keeps the existing `x-api-key` auth and `anthropic-version` header if that is the documented shape; the OpenAI surface uses bearer.
- Set discovery to compose `https://api.minimax.io/v1/models` (`models_path = "/v1/models"` under the origin base).
- Keep the existing `probe_model`, `probe_protocol`, `require_models`, status, capability block, and notes facts unchanged except where the note must no longer claim Anthropic-only.

For `deepseek`:

- Keep `base_url = "https://api.deepseek.com"`.
- Set `protocols = ["openai", "anthropic"]`.
- Declare explicit `openai_chat_completions` at `/chat/completions` and `anthropic_messages` at `/anthropic/v1/messages` (with the documented auth and static headers), keeping the existing discovery endpoint `GET /models` and existing verify facts.
- Do not declare Responses or any other surface unless first-party documentation confirms it.

The exact surface/auth/header values are gated by the work-package A evidence review; every value written into the asset must trace to a recorded first-party source. If a documented fact is unavailable, do not guess; keep the already-reviewed surfaces and record the gap.

### 6.2 Registration points

- `rust/crates/eggpool-provider-profile/tests/contract.rs`: update `derived_surfaces_match_the_runtime_normalization_shape` and add focused assertions for the exact composed URLs of both profiles' surfaces; the pinned id set does not change.
- `rust/tests/operations_o004.rs`: update the pinned base-URL/URL rows for `minimax` and add the new surface rows for both providers; keep the no-duplicated-version-segment assertion.
- `rust/assets/runtime-manifest.json`: re-lock `provider-templates` after the asset edit, and `configuration-template` if `rust/config.example.toml` changes.

### 6.3 Documentation and examples

- `docs/providers.md`: rewrite the MiniMax International section and the MiniMax troubleshooting paragraph so they no longer claim the OpenAI surface is unavailable; document the base-origin/paths relationship and note the optional US host as out of scope; add a DeepSeek surface note. Ensure the published roster's protocol and auth columns reflect the profiles.
- `rust/config.example.toml`: update the MiniMax and DeepSeek comment blocks (and any single-protocol claims) to agree with the new profile facts; keep them commented configuration-shape examples, with no credentials and no probe/discovery facts duplicated.

## 7. Ordered work packages

### Work package A — First-party evidence for the two profiles' surfaces

Intent: settle every mutable fact before editing the asset.

Required changes: review the first-party documentation for MiniMax and DeepSeek; record per provider: base URL, every documented protocol/surface and exact path, credential header shape per surface, static headers, discovery method/path, model-id style, and whether an exact probe model is named. Record the source and review date. Do not declare a surface for which the documentation does not confirm the path and auth shape.

Acceptance evidence: per-provider evidence matrix in the closure record; every asset value traces to a row.

### Work package B — Update the two bundled profiles

Intent: expose the additional surfaces through the shared contract.

Required changes: section 6.1 only.

Acceptance evidence: the asset parses and validates; each `surface_url` returns the exact reviewed URL; every surface URL starts with its profile base URL and contains no duplicated version segment.

### Work package C — Update pinned and focused regression tests

Intent: keep the contract and runtime projection assertions truthful and make the new URLs observable.

Required changes: section 6.2; add focused assertions for all retained and added composed URLs.

Acceptance evidence: focused contract and operations tests pass; the existing MiniMax Anthropic URL and DeepSeek OpenAI URLs are asserted unchanged.

### Work package D — Documentation, example, and hash lock

Intent: keep published facts and the manifest lock in step.

Required changes: section 6.3 and the manifest re-lock.

Acceptance evidence: docs and example agree with the asset; `build_manifest` passes; the M002 publication guard (if landed) passes.

### Work package E — Planning state and verification

Intent: record the closure honestly.

Required changes: run the focused and full verification commands, then write `plans/closure/provider-roster/003-status.md` and update the roadmap/registry rows.

Acceptance evidence: closure evidence with commands actually run; roadmap and registry links pass the planning guards.

## 8. Failure, cancellation, restart, contention semantics

- The roster asset is compiled in; a rebuilt binary carries the new surfaces and a stale binary keeps the old profile. No runtime reload path is added.
- No request, lock, task, or durable state is touched; there is no cancellation or contention surface.
- The hash lock fails closed if the asset or edited example changes without a re-lock.
- A partially applied asset edit cannot ship: the contract tests and the pinned hash fail in the same change set.
- If another roster milestone edits the same asset concurrently, integrate the entries and recompute the manifest hash from the merged bytes; do not carry a stale lock.

## 9. Compatibility and migration

- No migration and no runtime schema change.
- Existing operator configurations are independent of the bundled asset and are not rewritten. A previously generated operator block keeps working.
- The MiniMax Anthropic Messages composed URL and DeepSeek OpenAI Chat/Discovery URLs are unchanged. MiniMax discovery changes from the current `/anthropic/v1/models` composition to the documented `/v1/models`; this affects newly generated configurations and is recorded as the correction it is.
- The bundled MiniMax base URL changes from `https://api.minimax.io/anthropic` to the origin `https://api.minimax.io` so the surface paths compose; a newly generated template uses the origin and explicit paths, while an existing operator block remains valid.
- New surfaces are additive; no existing surface, id, status, probe, or note is removed except the stale single-protocol claim.

## 10. Required tests

- `rust/crates/eggpool-provider-profile/tests/contract.rs` — updated derived-surfaces test; exact composed URL/path assertions for every MiniMax and DeepSeek surface; generic absolute-base/no-trailing-slash/auth-mode checks; pinned id set unchanged.
- `rust/tests/operations_o004.rs` — updated MiniMax/DeepSeek endpoint pins; new exact surface URL assertions; no duplicated version segment; presence list unchanged.
- `rust/tests/build_manifest.rs` — re-locked asset and example hashes match committed bytes.
- `tests/tooling/test_provider_roster_publication.py` (if M002 has landed) — asset/docs/example agreement, including the MiniMax/DeepSeek example blocks.
- `tests/tooling/test_milestone_identifiers.py` and `tests/tooling/test_plan_status_consistency.py` — planning state.
- No provider network request, credential, or probe is involved.

## 11. Required verification commands

Focused first:

```bash
cargo test --manifest-path rust/Cargo.toml -p eggpool-provider-profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o004 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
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
git diff --check
```

Rust tests run serial (`--test-threads=1`); the closure record lists exactly which commands ran.

## 12. Documentation updates

- `docs/providers.md` — MiniMax section and troubleshooting correction; DeepSeek provider-specific note; published roster rows reflect protocols/auth.
- `rust/config.example.toml` — MiniMax and DeepSeek example blocks and comments agree with the profile facts.
- `architecture/deep-dive-providers.md` — only if it repeats the single-protocol facts or roster counts; keep the shared contract as the single editable asset.
- `plans/subsystems/provider-roster-roadmap.md` and `plans/registry.md` — milestone status and closure links.
- No release README or changelog change unless the repository's release-doc validator requires one; do not edit canonical docs or ADRs.

## 13. Acceptance criteria

- `minimax` exposes Anthropic Messages, OpenAI Chat Completions, and (when first-party confirmed) OpenAI Responses, with exact composed URLs and documented per-surface auth/headers; its Messages URL is unchanged.
- `deepseek` exposes OpenAI Chat Completions and Anthropic Messages, with exact composed URLs and documented auth/headers; its OpenAI Chat and discovery URLs are unchanged.
- Every declared surface composes under its profile base URL with no duplicated version segment.
- Provider ids, statuses, probe facts, capability metadata, and model-wire hints are unchanged; no new provider id exists.
- `docs/providers.md` and `rust/config.example.toml` state the surfaced protocol families truthfully; `build_manifest` passes after re-lock.
- The focused and full verification commands in section 11 pass; the closure record documents the evidence.
- No runtime, schema, configuration leaf, migration, wire codec, routing, quota, health, transport, or public surface changed.

## 14. Stop conditions

Stop and report rather than improvise when:

- A provider's first-party documentation does not confirm a surface path, auth header, static header, or discovery URL; keep the existing confirmed surfaces, record the gap, and do not guess.
- Confirming a fact would require a credential, live probe, or provider account; that is out of scope.
- The shared contract cannot express the required dual-root surfaces without changing the contract; stop and register that change with the contract owner.
- A change would require a configuration leaf, migration, schema, runtime, wire codec, routing, quota, health, transport, or public surface change; register it separately.
- Another provider's facts would need to change; that is not this milestone.
- The repository state contradicts a canonical invariant or accepted ADR.

## 15. Closure evidence required

Create `plans/closure/provider-roster/003-status.md` containing:

- the implementation commit(s);
- a requirement-to-evidence matrix for every acceptance criterion;
- the per-provider evidence matrix (source, review date, fact, value, disposition);
- the commands run and results, labelled local or CI truth;
- invariant/security/compatibility review: unchanged ids/statuses/probes, no credentials, exact URL composition, unchanged existing URLs, no runtime/schema/public change, manifest re-lock;
- docs/example evidence and any gap dispositions;
- unresolved findings with severities and dispositions;
- the closure disposition and registry/roadmap updates, including the unblock audit.

## 16. Handoff notes

- Baseline is `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7` on `feat/auto-20261227-6c81a78f`; confirm the tree is current before editing.
- Do not change `minimax-cn`, any other provider, or any model capability block.
- The asset is pinned by the runtime manifest; re-lock it in the same change set.
- Coordinate with `provider roster M001` and `provider roster M002` if they land first because the same asset, tests, and publication files are shared.
- Rust tests are serial (`--test-threads=1`).
