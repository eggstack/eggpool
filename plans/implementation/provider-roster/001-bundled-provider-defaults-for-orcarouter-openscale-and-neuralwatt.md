# Provider Roster Milestone 001 — Bundled Provider Defaults for OrcaRouter, OpenScale, and NeuralWatt

Status: ready

Repository baseline: `75ff645c526fbc1772fcdaa8061f498504c98a22` (branch `feat/routing-exposure-provider-family-correction`)

Source roadmap:

- `plans/subsystems/provider-roster-roadmap.md#milestone-001--bundled-provider-defaults-for-orcarouter-openscale-and-neuralwatt`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition` — provider topology, upstream credentials, and routing configuration stay in operator-owned TOML and environment files.
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative` — upstream accounts describe provider credentials and capacity, never downstream people.
- `plans/000-long-term-specification.md#4-protocol-and-compatibility` — EggPool serves OpenAI Chat Completions, Responses, and Anthropic Messages surfaces.
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms` — provider identity, wire surface, and model-catalog authority.
- `plans/002-long-term-roadmap.md#phase-1--transport-and-admission-hardening-sustaining` — sustaining provider correctness without widening runtime ownership.
- `plans/003-planning-process.md#5-agent-handoff-contract` — the handoff contract this plan is written against.

Applicable ADRs:

- None required. The bundled roster is reviewed bootstrap metadata. This change adds no runtime owner, no durable dependency, no authentication semantics, no generation or lease boundary, and no public compatibility contract.

Primary class: capability

## 1. Objective

Add three providers to the bundled roster so they are EggPool defaults:
`orcarouter`, `openscale`, and `neuralwatt`.

After this milestone an operator on any of the three upstreams selects the
provider by id instead of transcribing an endpoint by hand: the provider
appears in `eggpool connect list`, in the interactive connect wizard, in the
console provider picker, and in the member account picker, and it is published
in the operator roster with the same fields as every other bundled provider.

The milestone is one data change plus its registration points. It adds no
runtime behavior.

## 2. Why this milestone is ready

- The shared provider-profile contract is stable and closed. `shared-provider-profile-contract` M001 and `shared-provider-profile-contract` M002 are closed, and the contract's schema and validator are the authority every entry must satisfy.
- The two predecessor metadata workstreams are closed and terminal. `provider-profile-metadata` M001 is closed with no successor registered, and that roadmap's non-goals exclude adding providers, so this milestone opens a new workstream instead of reopening a closed one.
- No dependency is missing. The roster asset, its readers, the id pin, the hash lock, and the published roster all exist and are stable.
- The three providers publish their own endpoint, authentication, and protocol contracts, so the evidence needed for a bounded entry is available from first-party sources.
- No credentialed evidence is required to land an entry, so the milestone is not gated on a provider account.

## 3. Current implementation evidence

Roster asset and readers:

- `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml` — the single editable bundled roster asset, 23 providers today. It is embedded at compile time and read through one adapter, `rust/src/provider_profile.rs`, whose module comment states that this is the only place EggPool reads it.
- `rust/src/operations/config_mutation.rs` — `load_provider_templates` parses the embedded document into the templates that `eggpool connect list` prints and the interactive wizard selects from, and `provider_block_from_table` renders a selected template into a configuration block.
- `rust/src/server/dashboard/admin.rs` and `rust/src/server/member_surface.rs` — the console and member provider pickers take their option list from `bundled_profiles()`, so a bundled provider id is offered in both surfaces without any per-provider code.
- `rust/src/config.rs` — `ProviderConfig` carries the runtime configuration shape, and the runtime configuration schema does not consult the bundled asset; a bundled profile is a bootstrap fact, and an operator-configured provider block stands on its own.

Registration points that must move with the asset:

- `rust/crates/eggpool-provider-profile/tests/contract.rs` — `provider_ids_are_stable_across_the_extraction` asserts the bundled id set exactly, so adding a provider fails this test until the pin is updated. The same file's generic assertions already prove every profile carries an absolute base URL without a trailing slash and at least one protocol.
- `rust/tests/operations_o004.rs` — `bundled_templates_parse_with_stable_ids_and_well_formed_endpoints` asserts each bundled template is present, that its base URL is absolute and unslashed, and that every bundled entry declares a known auth mode from `bearer`, `api_key`, or `none`; `shared_profile_projection_matches_the_canonical_document` proves the canonical document and the shared-contract projection agree provider by provider over the whole document.
- `rust/assets/runtime-manifest.json` — the `provider-templates` entry pins the sha256 of the roster asset with `identity: "exact"`, and the `configuration-template` entries pin `rust/config.example.toml` and `rust/config.sbc.example.toml`. `rust/tests/build_manifest.rs` re-derives every hash and fails on drift.

Published roster and examples:

- `docs/providers.md` — the published roster table lists each bundled provider's id, base URL, protocols, auth, and credential environment variable.
- `rust/config.example.toml` — the popular-provider defaults section carries commented configuration-shape examples, including one for `neuralwatt` that is not a bundled profile today.

Current state of the three requested providers:

- `fireworks`, `ollama-local`, `lmstudio-local`, and `custom-compatible` are already bundled defaults and are unchanged by this milestone.
- `neuralwatt` exists only as the commented example at `rust/config.example.toml`; it is absent from the bundled asset, so it appears in no picker and in the published roster.
- `orcarouter` and `openscale` appear nowhere in the tree. Their first-party sites state an OpenAI-compatible base URL (`https://api.orcarouter.ai/v1` and `https://api.openscale.so/v1` respectively), an OpenAI SDK integration, and a model-id style of `provider/model`.

Contract facts this milestone must satisfy:

- The profile schema is `deny_unknown_fields`: only the fields the shared contract declares may appear in an entry.
- `protocols` accepts only `openai` and `anthropic`.
- An auth mode is one of `bearer`, `api_key`, `raw_authorization`, or `none`; the runtime-side template test narrows this to `bearer`, `api_key`, or `none`.
- A base URL is absolute http(s) and carries no trailing slash.
- A path template is an absolute path whose only placeholder is `{model}`.
- A declared wire surface must be one of `openai_chat_completions`, `openai_responses`, `anthropic_messages`, `gemini_interactions`, or `gemini_generate_content`; lower priority values are preferred when a provider declares several.
- A `model_wire` entry must name a surface the profile actually serves, or validation fails.
- A structured `models_endpoint` and the legacy `models_method`/`models_path` pair must agree when both are declared.
- A static header on a credential header may not carry a literal value.

## 4. Invariants that must not regress

- One editable roster asset. No second copy of these provider facts anywhere in the tree, and no new file that duplicates them.
- No credential material in profile data. The parser rejects `api_key`, `api_key_env`, and `value_env`; the added entries carry none.
- Existing provider ids stay stable. No existing entry is renamed, dropped, reordered in effect, or edited.
- Every base URL and path composes without duplicating or dropping a version segment; no composed URL contains `/v1/v1`.
- A declared protocol, wire surface, and auth shape match the endpoint family the provider actually exposes.
- A verification model is never taken from a marketing name. An entry with no first-party probe model declares no probe model.
- Model and capability hints stay conservative, and an unknown fact stays unknown. This milestone ships no `model_wire` hint for the three added entries.
- `rust/src/provider_profile.rs` remains the only EggPool reader of the shared asset.
- Provider and account routing, quota, health, retry, transport, wire codecs, catalog refresh, persistence, and the public HTTP surface are unchanged.
- No new configuration leaf, and the default upstream stays OpenCode Go.

## 5. Scope

### In scope

- A bounded first-party review of the three providers' base URL, authentication shape, model-discovery endpoint, protocol families, and declared surfaces, with the source and review date recorded per provider.
- Three new provider entries in `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml`.
- The pinned id set in `rust/crates/eggpool-provider-profile/tests/contract.rs`.
- Focused regression evidence for the three entries: presence, absolute base URL, known auth mode, exact composed chat URL, exact composed discovery URL, and no duplicated version segment.
- The runtime-manifest hash lock for the roster asset, and for `rust/config.example.toml` if that file changes.
- The published roster in `docs/providers.md` and the popular-provider section of `rust/config.example.toml`.
- The registry and roadmap state for this milestone.

### Explicitly out of scope

- Any live provider traffic, credentialed probe, or CI step that contacts a provider.
- Any runtime freshness check, periodic endpoint verification, or web scraping.
- Any change to an existing provider's facts, id, or status.
- Any change to the runtime configuration schema, a new configuration leaf, a migration, a durable store, or the public HTTP surface.
- Any change to routing, quota, health, quarantine, retries, transport, wire codecs, or catalog refresh.
- Per-model wire-surface hints for the three added entries, and any `static_models` seed for them.
- A provider SDK, a new upstream protocol, and any change to the wire kernel.
- Reopening or editing any closed milestone, plan, or closure record under another subsystem.
- Changing the default upstream in `rust/config.example.toml`.

## 6. Required production changes

### 6.1 `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml`

Add three entries. Each entry carries the connection facts the first-party review
confirmed and nothing else. The shape below is the target; the values marked as
gated are settled by the review, and the review's disposition is what the
closure record states.

```toml
[providers.orcarouter]
# OrcaRouter — OpenAI-compatible gateway over 200+ upstream models.
# Base URL and surfaces transcribed from the provider's own documentation
# (review date and source in the closure record). The Anthropic Messages
# surface is declared only if that source confirms both the path and the
# credential header shape; otherwise the entry stays on the OpenAI family.
id = "orcarouter"
base_url = "https://api.orcarouter.ai/v1"
protocols = ["openai"]
display_name = "OrcaRouter"
status = "unverified"
category = "aggregator"
region = "global"
recommended = false
notes = "OpenAI-compatible gateway; provider/model model ids"

[providers.orcarouter.auth]
mode = "bearer"

[providers.orcarouter.verify]
probe_protocol = "openai"
require_models = false
```

When the review confirms the Anthropic Messages surface, `protocols` becomes
`["openai", "anthropic"]` and the surface is declared as below. The surface is
what makes the Anthropic family real for this provider, so neither is declared
without the other.

```toml
[providers.orcarouter.wire_surfaces.anthropic_messages]
path_template = "/messages"
priority = 100

[providers.orcarouter.wire_surfaces.anthropic_messages.auth]
mode = "api_key"
header = "x-api-key"

[[providers.orcarouter.wire_surfaces.anthropic_messages.headers]]
name = "anthropic-version"
value = "2023-06-01"
```

```toml
[providers.openscale]
# OpenScale — OpenAI-compatible endpoint for open-weight models.
# Base URL and surfaces transcribed from the provider's own documentation
# (review date and source in the closure record).
id = "openscale"
base_url = "https://api.openscale.so/v1"
protocols = ["openai"]
display_name = "OpenScale"
status = "unverified"
category = "aggregator"
region = "global"
recommended = false
notes = "OpenAI-compatible endpoint for open-weight models; provider/model model ids"

[providers.openscale.auth]
mode = "bearer"

[providers.openscale.verify]
probe_protocol = "openai"
require_models = false
```

```toml
[providers.neuralwatt]
# NeuralWatt — direct OpenAI-compatible endpoint.
# The base URL is the one already published in the example configuration;
# the entry ships only after the provider's own documentation confirms the
# endpoint, the authentication shape, and the model listing.
id = "neuralwatt"
base_url = "https://api.neuralwatt.com/v1"
protocols = ["openai"]
display_name = "NeuralWatt"
status = "unverified"
category = "direct"
region = "global"
recommended = false
notes = "OpenAI-compatible endpoint; confirm the model listing before production use"

[providers.neuralwatt.auth]
mode = "bearer"

[providers.neuralwatt.verify]
probe_protocol = "openai"
require_models = false
```

Rules the three entries must satisfy:

- `status` is `verified` only when the review confirmed the base URL, the
  authentication shape, and the discovery endpoint for every declared
  protocol. Otherwise it is `unverified`. The `experimental` value the
  roster uses for the two MiniMax entries and the native Gemini entry is not a
  fit for these three and is not used.
- `recommended` is `false` for all three. The `*` marker in `eggpool connect list` is an operator-facing preference, and a new entry does not earn it by landing.
- `region` is `global` unless the review names a region. It is a presentation field only and is stripped from the rendered configuration; it is never inferred from a brand's country of origin.
- `verify.probe_model` is present only when a first-party source names an
  exact model id. With no probe model, `require_models` is `false`, so a
  discovery that cannot be confirmed does not block the provider.
- A `models_endpoint` table is declared only when the review confirms the
  listing's method and path. Otherwise the runtime's conventional `GET /models` default applies, and the entry says so.
- A second surface is declared only with first-party confirmation of the path
  and the credential header shape. A provider that speaks Anthropic Messages
  through the standard SDK shape needs `auth.mode = "api_key"` with
  `header = "x-api-key"` and the `anthropic-version` static header; a
  bearer-only gateway does not get an Anthropic surface by assertion.

### 6.2 `rust/crates/eggpool-provider-profile/tests/contract.rs`

Extend the expected id list in
`provider_ids_are_stable_across_the_extraction` with `neuralwatt`,
`openscale`, and `orcarouter`. The assertion is an exact set comparison, so
this edit is the gate that admits the new entries and it must land in the same
change set as the asset.

### 6.3 `rust/assets/runtime-manifest.json`

Re-lock the `provider-templates` sha256 after the asset edit. If
`rust/config.example.toml` changes in the same change set, re-lock the
`configuration-template` entry for that file as well. The hash is derived from
the committed file bytes; the manifest test fails until it is re-locked.

### 6.4 `rust/tests/operations_o004.rs`

Extend the presence list in
`bundled_templates_parse_with_stable_ids_and_well_formed_endpoints` with the
three ids, and add a focused test that asserts, for each of the three, the
exact base URL, the auth mode, the composed chat-completions URL, and the
composed model-listing URL, and that neither composed URL contains a
duplicated version segment.

### 6.5 `docs/providers.md`

Add a row for each new entry to the published roster table, with the same
columns as every other row: provider, id, base URL, protocols, auth, and the
credential environment variable. An entry that is not `verified` is listed
under the experimental table with the reason, not in the verified table.

### 6.6 `rust/config.example.toml`

Replace the `neuralwatt` block with a block that matches the bundled entry,
and add commented blocks for `orcarouter` and `openscale` in the
popular-provider defaults section. These blocks are configuration-shape
examples: they carry the id, base URL, protocols, an account, and the auth
shape, and they do not carry a probe model, a discovery contract, or any other
fact the roster owns.

## 7. Ordered work packages

### Work package A — First-party evidence review for the three providers

Intent: settle every externally mutable fact about the three providers before
any of them is written into the roster, so no entry is a guess.

Required changes: no production change. Review each provider's own
documentation and record, per provider: the canonical base URL; the
authentication shape and header names; the model-listing method and path and
the response shape; the protocol families and per-surface paths; the model-id
style; and whether a probe model is named. Record the source and the review
date. Apply the disposition of the Fireworks deferral already on record: where
the listing shape is not explicitly first-party, the entry ships with
discovery not required and the uncertainty recorded, rather than a guessed
path.

Acceptance evidence: a per-provider matrix in the closure record with the
source, the review date, the fact, the value taken, and the disposition. Every
value written into the asset traces to a row.

### Work package B — The three roster entries

Intent: land the entries as the only editable roster asset.

Required changes: section 6.1 only.

Acceptance evidence: the bundled document parses and every profile validates
through the shared contract; the three ids appear in the registry; the
composed URLs are the ones the review settled.

### Work package C — Registration: id pin, hash lock, and the parity surface

Intent: keep the roster's identity and its hash lock in step with the asset.

Required changes: section 6.2, section 6.3, and the presence list in section
6.4.

Acceptance evidence: the pinned id-set test passes with the three new ids; the
manifest test passes with the re-locked hashes; the canonical-versus-projected
parity test covers the three new entries without a difference.

### Work package D — Publication: the operator roster and the example configuration

Intent: make the new defaults discoverable in the same places as every other
bundled provider.

Required changes: section 6.5 and section 6.6.

Acceptance evidence: the published table states each new entry's id, base URL,
protocols, and auth; the example configuration's blocks agree with the roster
entries; the example configuration's hash is re-locked.

### Work package E — Focused regression evidence

Intent: make each new entry's composed upstream URLs observable, so a later
edit cannot silently compose a wrong endpoint.

Required changes: section 6.4.

Acceptance evidence: the focused test asserts, per new entry, the exact
composed chat URL and discovery URL and the absence of a duplicated version
segment.

### Work package F — Planning state

Intent: keep the registry and the roadmap truthful.

Required changes: the registry's active-roadmap row for this subsystem and
its dependency-ready plan row; the roadmap's milestone status row.

Acceptance evidence: the registry links this plan and the roadmap, the roadmap
names this plan, and the milestone-identifier tooling guard passes.

## 8. Failure, cancellation, restart, contention semantics

This milestone changes compiled-in data and the registration points around it.

- The roster asset is embedded at compile time, so a rebuilt binary carries the new entries. A stale binary keeps the previous roster; there is no runtime reload path for the roster and none is added.
- A stale runtime-manifest hash fails the manifest test rather than shipping silently. The hash lock is the drift detector.
- A half-written asset cannot be published: the change set lands the asset, the pin, and the hash lock together, and the id-set test fails on any entry that was added without the pin.
- An existing instance is unaffected until an operator adds a provider block for one of the new ids. No configuration is rewritten, and no account, credential, or routing state changes.
- Provider blocks are classified `Live` by `rust/src/config_reload_policy.rs`, so an operator's own provider block is applied by the existing rehash path without a restart. This milestone adds no reload key and changes no classification.
- The connect wizard writes the selected provider block through the existing mutation path, which classifies the transition before an atomic replace; a failed wizard run leaves the previous configuration intact. This milestone adds no new mutation path.
- No concurrency, cancellation, or contention surface is touched. There is no shared mutable state, no lock, and no task.

## 9. Compatibility and migration

- No migration. The roster is compiled-in data and the runtime schema is unchanged.
- No existing provider id changes, so no existing operator configuration, account binding, catalog row, or model exposure changes.
- `neuralwatt` keeps its id and its base URL, so an operator who hand-wrote that provider block keeps a valid block: the same id, the same base URL, the same protocol family, and the same authentication shape.
- The example configuration's `neuralwatt` block is a commented example and is not read by any instance.
- The three ids are new. A configuration naming an id the roster does not carry was already an ordinary operator-configured provider block, and that stays true.
- The runtime-manifest hash changes for the roster asset and, if the example configuration changes, for that file. The manifest records content hashes, not a compatibility surface.
- The published roster grows by three rows. No published field name or shape changes.

## 10. Required tests

- `rust/crates/eggpool-provider-profile/tests/contract.rs` — the pinned id set carries the three new ids; the shared contract's validation passes for every profile including the added ones; the generic per-profile assertions still hold for an absolute base URL without a trailing slash, a non-empty protocol list, and a known auth shape.
- `rust/tests/operations_o004.rs` — the presence list carries the three ids; every bundled entry still declares a known auth mode; the new focused test asserts the exact composed chat and discovery URLs for each added entry and that no composed URL contains a duplicated version segment.
- `rust/tests/operations_o004.rs` — `shared_profile_projection_matches_the_canonical_document` covers the three new entries: the canonical document and the shared-contract projection produce an identical runtime provider configuration for each.
- `rust/tests/build_manifest.rs` — the re-locked roster and example-configuration hashes match the committed bytes.
- `rust/tests/cli_contract.rs` — the CLI surface is unchanged: no new command, no changed flag, and `eggpool connect list` still prints the bundled roster.

Rust suites run serial (`--test-threads=1`).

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
uv sync --locked
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

The milestone-identifier guard lives in the tooling suite and must pass, because
this milestone introduces a subsystem name and a milestone number.

## 12. Documentation updates

- `docs/providers.md` — the roster table gains a row per new entry, and an entry that is not verified is listed with its status and reason.
- `rust/config.example.toml` — the popular-provider defaults section carries a configuration-shape block per new entry, and the existing `neuralwatt` block agrees with the roster entry.
- `architecture/deep-dive-providers.md` — if it names the bundled roster, its count and roster statements follow the new asset; if it does not, it is left alone.
- `plans/registry.md` and `plans/subsystems/provider-roster-roadmap.md` — the registry row for this subsystem and this plan, and the roadmap's milestone status row.
- No release document, README, or changelog change: the release surface does not name the bundled roster.

## 13. Acceptance criteria

- `orcarouter`, `openscale`, and `neuralwatt` are in the bundled asset, in the pinned id set, and in the registry, and each validates through the shared contract.
- Each of the three entries carries a first-party disposition for its base URL, authentication shape, and discovery endpoint, with the source and the review date recorded in the closure record.
- The composed chat-completions URL and the composed model-listing URL for each entry are asserted exactly, and no composed URL contains a duplicated version segment.
- The runtime-manifest hashes for the roster asset and for the edited example configuration match the committed bytes.
- The published roster in `docs/providers.md` states each new entry's id, base URL, protocols, and auth shape, and agrees with the asset.
- `eggpool connect list` prints the three new entries, and the console and member provider pickers offer them, with no per-provider code.
- The three entries carry no credential material, no `model_wire` hint, and no `static_models` seed.
- Every existing provider's facts, id, and status are byte-identical to the baseline.
- No runtime, schema, configuration leaf, migration, public API, routing, quota, health, retry, transport, or catalog behavior changed.
- The full verification set in section 11 passes.

## 14. Stop conditions

Stop and report rather than improvise when:

- A provider's first-party documentation is unavailable, contradictory, or does not confirm the endpoint, the authentication shape, or the discovery endpoint. The entry is not written on a guess; the milestone records the gap and the other entries still land.
- Confirming a fact would require a credential, a live probe, or a provider account. Such a fact is out of scope for this milestone.
- Adding an entry would require a configuration leaf, a migration, a durable store, a public API change, a new runtime owner, or a change to the wire kernel. That is a separately scoped plan.
- A provider needs a protocol family EggPool does not serve. That is a separately scoped plan with its own evidence.
- The shared contract would have to change to admit one of the three entries. The contract is closed and owned elsewhere; stop and register the change with that owner.
- The review contradicts a canonical invariant or the baseline evidence. Record the discrepancy rather than resolving it silently.
- An existing provider's facts turn out to need a correction. That is a corrective pass under the closed provider-profile-metadata workstream, not this milestone.
- The scope grows into routing, quota, health, retries, transport, or catalog refresh.

## 15. Closure evidence required

Create `plans/closure/provider-roster/001-status.md` with:

- the implementation commit;
- a requirement-to-evidence matrix, one row per acceptance criterion, stating what its own cited evidence shows and using the closure template's result vocabulary;
- the per-provider first-party evidence matrix: source, review date, fact, value, and disposition, including the disposition of every fact the review could not confirm;
- the commands run, with results, labelled as local or CI truth, and no command that was not run;
- the invariant review: one asset, no credential material, stable existing ids, exact path composition, conservative hints, and unchanged routing, quota, health, transport, catalog, and public surfaces;
- the docs and ops evidence: the published roster rows, the example configuration blocks, and the re-locked manifest hashes;
- the unresolved findings with severities and dispositions, including the deferred discovery uncertainty for any added entry;
- the disposition: `closed` only if every acceptance criterion is supported and no critical or high finding is unresolved; otherwise `conditionally closed` with the exact remaining evidence;
- the registry and roadmap updates, and the unblock audit.

## 16. Handoff notes

- The change is data plus registration. There is no runtime behavior to design, and an implementation agent should not add a per-provider branch anywhere.
- The evidence review is the work. An entry written before its facts are confirmed is the defect this milestone exists to prevent.
- The id-set test is an exact set comparison and is the gate: an agent that adds an entry without the pin will see the failure and should update the pin in the same change set, not weaken the assertion.
- The runtime manifest is hash-locked; re-lock it from the committed bytes and do not edit a hash by hand to make a test pass.
- The roster asset is embedded at compile time; a rebuild is what makes a change effective.
- Rust suites run serial with `--test-threads=1`. Strict Clippy with `-D warnings` is a repository invariant; no baseline allowlist.
- No credential, prompt, raw body, or cache key enters the asset, the tests, or the closure record.
- The protected path `artifacts/eggpool-eggfetch-030` is not part of this change and is not touched.
