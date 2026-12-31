# Provider Roster Roadmap

Status: active

Repository baseline reviewed: `75ff645c526fbc1772fcdaa8061f498504c98a22` (branch `feat/routing-exposure-provider-family-correction`)

Long-term references:

- `plans/000-long-term-specification.md#1-product-definition` — EggPool aggregates multiple provider accounts behind OpenAI Chat Completions-compatible and Anthropic Messages surfaces, and provider topology, upstream credentials, and routing configuration stay in operator-owned TOML and environment files.
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative` — upstream accounts describe provider credentials and capacity, never downstream people.
- `plans/000-long-term-specification.md#4-protocol-and-compatibility` — EggPool serves OpenAI Chat Completions, Responses, and Anthropic Messages surfaces.
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms` — provider identity, wire surface, and model-catalog authority.
- `plans/002-long-term-roadmap.md#phase-1--transport-and-admission-hardening-sustaining` — sustaining provider correctness without widening runtime ownership.
- `plans/003-planning-process.md#2-document-classes` — interim planning classes and the handoff contract.

Related ADRs:

- None required. The bundled roster is reviewed bootstrap metadata: it adds no runtime owner, no durable dependency, no authentication semantics, no generation boundary, and no public compatibility contract.

Predecessor work (closed, not reopened):

- `plans/subsystems/provider-profile-metadata-corrective-roadmap.md` — audited the bundled entries against first-party documentation; its `provider-profile-metadata` M001 is closed and terminal, and the roadmap's non-goals exclude adding providers.
- `plans/subsystems/provider-profile-metadata-planning-reconciliation-corrective-roadmap.md` — reconciled that closed roadmap's state with the registry.
- `plans/subsystems/shared-provider-profile-contract-roadmap.md` — extracted the neutral contract crate; `shared-provider-profile-contract` M001 and `shared-provider-profile-contract` M002 are closed, and that workstream owns the contract, not the roster.
- `plans/subsystems/provider-transport-roadmap.md` — closed; transport ownership is not reopened by roster work.

## 1. Purpose and ownership boundary

This workstream owns the bundled provider roster: the set of providers EggPool
ships as defaults, and the first-party evidence behind each entry's connection
facts.

It owns exactly one editable data asset, `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml`,
and the registration points that keep that asset authoritative:

- the roster's runtime readers — `eggpool connect list`, the interactive connect wizard
  (`rust/src/operations/config_mutation.rs`), the console provider picker
  (`rust/src/server/dashboard/admin.rs`), and the member account picker
  (`rust/src/server/member_surface.rs`), all of which read the one document
  through `rust/src/provider_profile.rs`;
- the roster's identity pin, `rust/crates/eggpool-provider-profile/tests/contract.rs`;
- the roster's published roster, `docs/providers.md` and the popular-provider
  section of `rust/config.example.toml`;
- the asset's hash lock, `rust/assets/runtime-manifest.json`, guarded by
  `rust/tests/build_manifest.rs`.

It does not own accounts, credentials, provider health, quota, routing
preference, retry policy, transport, wire codecs, catalog refresh, runtime
generation, or the public HTTP surface. A bundled profile states a connection
contract; the runtime keeps every operational decision.

Provider facts are transcribed from current first-party provider documentation.
A sibling repository is comparison evidence only, never authority.

## 2. Work classification

### Invariants

- One editable roster asset. No second copy of provider facts anywhere in the tree.
- Provider ids are stable. A rename or a drop is a reviewed compatibility change, never an editing convenience.
- Profile data carries no credential material; the contract parser rejects `api_key`, `api_key_env`, `value_env`, and any other secret reference.
- A base URL is absolute http(s) without a trailing slash, and every path composes without duplicating or dropping a version segment.
- A declared protocol, wire surface, and auth shape match the endpoint family the provider actually exposes.
- A verification model is never inferred from a marketing name.
- Model and capability hints stay conservative; an unknown fact stays unknown.
- The roster is reviewed bootstrap metadata, not a freshness-checked registry.

### Capabilities

- An operator can select a bundled provider by id, without hand-writing a provider block.
- `eggpool connect list` and the connect wizard offer the bundled providers.
- The console and member provider pickers offer the bundled providers.
- The published roster states each bundled provider's id, base URL, protocols, auth shape, and status.

### Infrastructure

- The neutral shared contract crate and its embedded asset, the id-set pin, and the runtime-manifest hash lock.

### Polish

- Roster copy in the operator documentation and the example configuration.

## 3. Non-goals

- No live provider traffic, no credentialed probe in CI, and no runtime freshness check.
- No automatic web scraping or periodic endpoint verification.
- A generic base URL alone does not justify a bundled entry; an entry is for a provider with a nontrivial contract or a well-known local runtime.
- No second provider catalog owner, no provider SDK, and no new upstream protocol.
- No change to an existing provider's id, ordering, or already-published surface URL. Later milestones may add a reviewed protocol surface to an existing provider with first-party evidence; a corrective that changes a published fact is a separate, explicitly evidence-scoped plan.
- No change to routing, quota, health, retries, transport, wire codecs, catalog refresh, persistence, or the public HTTP surface.
- No new configuration leaf, and no change to the default upstream.
- No reopening of a closed milestone under another subsystem.

## 4. Current state

The bundled roster holds 26 providers: `opencode-go`, `minimax`, `minimax-cn`, `openrouter`, `ollama-local`, `lmstudio-local`, `llamacpp-local`, `vllm-local`, `localai-local`, `custom-compatible`, `openai`, `anthropic`, `groq`, `deepinfra`, `gemini`, `gemini-native`, `xai`, `mistral`, `siliconflow`, `deepseek`, `together`, `fireworks`, `alibaba`, `meta`, `moonshot`, `zai`.

The single asset is embedded at compile time and read through one adapter,
`rust/src/provider_profile.rs`; the runtime configuration schema does not
consult it, so a bundled profile is a bootstrap fact and an operator-configured
provider block is independent.

Four of the providers an operator asked to have as defaults are already bundled:
Fireworks AI, Ollama, LM Studio, and the generic custom-compatible endpoint.

Three are not:

- `orcarouter` — no entry anywhere in the tree. OrcaRouter documents an OpenAI-compatible endpoint at `https://api.orcarouter.ai/v1` and states that Anthropic SDK code also works against it.
- `openscale` — no entry anywhere in the tree. OpenScale documents an OpenAI-compatible endpoint at `https://api.openscale.so/v1` and documents Chat Completions, Responses, and Anthropic Messages surfaces.
- `neuralwatt` — an example-only block in `rust/config.example.toml`. It is absent from the bundled asset, so it never appears in `eggpool connect list`, in either provider picker, or in the published roster.

One known deferral already on record applies to this workstream's evidence
discipline: the Fireworks OpenAI-shape model listing is not explicitly
first-party, and that discovery uncertainty was deferred rather than guessed
(`plans/closure/provider-profile-metadata/001-status.md`).

## 5. Target architecture

```text
first-party provider documentation
          |
          v
bounded per-provider evidence matrix (source, review date, disposition)
          |
          v
one bundled roster asset  ->  runtime readers (connect wizard, console, member)
          |
          +--> pinned provider id set
          +--> hash-locked runtime manifest
          +--> published operator roster
```

No runtime web dependency is introduced. The evidence matrix is recorded in the
milestone's closure record and, per provider, as a comment beside the entry it
justifies.

## 6. Dependency graph

- Interface: the shared provider-profile contract — stable, closed, and the
  schema every entry must satisfy.
- Hard: none. The roster asset, its readers, and the contract are all in place.
- Soft: the runtime-manifest hash lock, re-locked in the same change set as the
  asset edit.
- Soft: the roster's published surfaces, updated in the same change set as the
  asset edit.
- Operational: none. No credentialed evidence is required to land an entry.

## 7. Milestones

### Milestone 001 — Bundled provider defaults for OrcaRouter, OpenScale, and NeuralWatt

Class: capability.

Objective: add `orcarouter`, `openscale`, and `neuralwatt` to the bundled
roster so all three are EggPool defaults — selectable in `eggpool connect`,
offered in the console and member pickers, published in the roster, and
configurable by provider id.

Dependencies: none hard. Interface dependency on the closed shared
provider-profile contract.

Deliverable boundary: the bundled asset, the id-set pin, the runtime-manifest
hash lock, the published roster, the example configuration, and focused
regression evidence. Nothing else.

User or operator value: an operator on these three upstreams configures a
provider by id instead of transcribing an endpoint by hand, and the three
providers are visible in the same place as every other bundled provider.

Exit conditions:

- every added entry carries a first-party disposition for its base URL, auth shape, and discovery endpoint;
- the three ids are in the pinned id set and the asset parses and validates through the shared contract;
- the published roster and the example configuration agree with the asset;
- the runtime manifest hash lock is re-locked and the manifest test passes;
- focused composition tests prove the composed chat and discovery URLs for each added entry;
- no existing provider's facts, id, runtime behavior, or public surface changed.

Deferred work: per-model wire-surface hints for the three providers, a
credential-verification policy that leaves the deferred state, and any regional
or operator-specific endpoint variant.

Implementation plan: `plans/implementation/provider-roster/001-bundled-provider-defaults-for-orcarouter-openscale-and-neuralwatt.md`

### Milestone 002 — Example-default endpoint and published-roster correction

Class: polish.

Objective: correct the confirmed stale base URLs in the popular-provider example
defaults (Novita and Hyperbolic), reconcile `docs/providers.md` with the
bundled asset's status vocabulary and section placement, publish the ten
example-only provider definitions as a distinct non-bundled category, and add a
pure-file tooling guard that fails when the asset, the published roster, and
the example configuration drift apart.

Dependencies: none hard. Soft file-sharing edges with `provider roster M001`
(shared example configuration and manifest lock), `provider roster M003`
(example and published roster), and `provider roster M004` (example-only table
membership); re-run the guards after rebase.

Deliverable boundary: `rust/config.example.toml`, `docs/providers.md`, a new
`tests/tooling/test_provider_roster_publication.py`, and the
`rust/config.example.toml` hash lock in `rust/assets/runtime-manifest.json`.
No bundled provider facts, ids, or ordering change.

User or operator value: an operator copying a popular-provider example gets
the provider's current documented endpoint, and the published roster is a
trustworthy map of what is bundled, what each provider's status is, and what
the examples offer beyond the bundled set.

Exit conditions:

- Novita and Hyperbolic example base URLs match current first-party documentation, and every remaining example-only base URL carries a recorded first-party disposition;
- `docs/providers.md` defines the asset's status vocabulary and places every bundled provider under the section matching its asset status;
- the ten example-only providers appear as non-bundled entries and are neither returned by `eggpool connect list` nor offered by a provider picker;
- the new tooling guard fails on a deliberate mutation of a status group or an example URL and passes on the corrected tree;
- the runtime manifest hash for `rust/config.example.toml` matches committed bytes and the manifest test passes;
- no bundled asset, runtime, schema, configuration leaf, route, or public surface changes.

Deferred work: promoting any example-only provider to a bundled entry, and any
runtime endpoint validation, provider SDK, or credentialed endpoint check.

Implementation plan: `plans/implementation/provider-roster/002-example-default-and-published-roster-correction.md`

### Milestone 003 — Additive protocol surfaces for MiniMax and DeepSeek

Class: capability.

Objective: complete the bundled `minimax` and `deepseek` profiles so the
protocol surfaces each provider currently documents are selectable through the
existing provider ids, without changing those ids or breaking any previously
composed surface URL.

Dependencies: none hard. Soft file-sharing edges with `provider roster M001`
(same asset, id pin, operations test list, and manifest lock) and `provider
roster M002` (published roster and example format); integrate and re-run the
guards after rebase.

Deliverable boundary: the two existing profiles' surface, auth, header, and
discovery declarations, plus their contract and operations tests, the published
roster and affected example text, and the manifest locks for the edited pinned
files. No new provider id, no other provider's facts, and no change to status,
probe, capability, or model-wire hints.

User or operator value: an operator using the MiniMax or DeepSeek provider id
can select every protocol family the provider actually serves, including the
Anthropic-compatible surface each provider documents, without hand-writing a
second provider block.

Exit conditions:

- `minimax` and `deepseek` declare every first-party-confirmed protocol surface with exact composed URLs and documented per-surface auth and static headers;
- `minimax` keeps `https://api.minimax.io/anthropic/v1/messages`, composes discovery at `https://api.minimax.io/v1/models` when first-party confirmed, and scopes its Anthropic static header to the Anthropic surface;
- `deepseek` keeps its OpenAI Chat Completions and discovery URLs and adds its documented Anthropic Messages surface;
- every composed surface URL carries no duplicated version segment;
- ids, statuses, probe facts, capability metadata, model-wire hints, and all other bundled profiles are unchanged;
- the published roster and example blocks agree with the asset, and the manifest locks match committed bytes;
- no runtime, schema, configuration leaf, migration, wire codec, routing, quota, health, transport, or public surface changes.

Deferred work: MiniMax China and optional US host variants, DeepSeek surfaces
not confirmed by first-party documentation, and per-model wire-surface hints.

Implementation plan: `plans/implementation/provider-roster/003-additive-protocol-surfaces-for-minimax-and-deepseek.md`

### Milestone 004 — Bundled defaults for Meta Model API, Moonshot AI, and Z.ai

Class: capability.

Objective: add `meta` (Meta Model API), `moonshot` (Moonshot AI / Kimi), and
`zai` (Z.ai / GLM) to the bundled roster with their documented multi-protocol
surfaces, so each is selectable in `eggpool connect`, offered in the console
and member pickers, published in the roster, and configurable by provider id.

Dependencies: none hard. Soft file-sharing edges with `provider roster M001`
(same asset, id pin, operations-test presence list, and manifest lock),
`provider roster M002` (published-roster format, example-only table, and
publication guard), and `provider roster M003` (same asset and registration
points); integrate and re-run the guards after rebase.

Deliverable boundary: three new entries in the one roster asset and their
registration points — pinned id set, presence list, exact composed URL
assertions, runtime-manifest re-lock, published roster rows, example
configuration blocks, and the roadmap's roster count. No existing provider
entry changes.

User or operator value: an operator on Meta Model API, Moonshot AI, or Z.ai
configures the provider by id instead of transcribing multiple protocol
endpoints by hand, and the three appear wherever bundled providers are
offered.

Exit conditions:

- `meta`, `moonshot`, and `zai` validate through the shared contract, are in the pinned id set, and appear in the published roster and `eggpool connect list`/the provider pickers;
- each entry carries a first-party disposition for its base URL, per-surface authentication shape, and discovery endpoint, with source and review date recorded in the closure record;
- each new entry's exact composed surface URLs are asserted and carry no duplicated version segment;
- unknown facts stay unknown: conservative status, no inferred model-wire hints, and no credential-dependent claim;
- the runtime-manifest hashes for the roster asset and edited example match committed bytes;
- the published roster and example blocks agree with the asset, and the example-only table no longer lists `moonshot` or `zai`;
- every existing provider's facts, id, status, and ordering are unchanged;
- no runtime, schema, configuration leaf, migration, public API, routing, quota, health, retry, transport, or catalog behavior changes.

Deferred work: regional or provider variants, a GLM Coding Plan entry, model
seed and wire-surface hints, and the policy decision about promoting plain
OpenAI-compatible providers without a multi-protocol contract.

Implementation plan: `plans/implementation/provider-roster/004-bundled-defaults-for-meta-moonshot-and-zai.md`

## 8. Cross-cutting requirements

Storage/migration: none. The roster is a compiled-in asset.

Protocol/compat: every added entry states the endpoint family it actually
exposes; a second surface is declared only with first-party evidence.

Security/auth: no credential in profile data; the contract parser rejects it.

Concurrency/cancellation/recovery: none. The change is data-only.

Observability: no new diagnostic.

Performance: no runtime cost; the asset is embedded once at compile time.

Docs/ops: the published roster and the example configuration state the new
entries with the same fields as every other entry.

## 9. Verification strategy

Qualification includes:

- TOML parse and registry construction for the whole bundled document;
- the shared contract's validation for every profile, including the added ones;
- the pinned id-set test;
- the canonical-versus-projected parity test over the whole document;
- focused path-composition fixtures for each added entry, proving the composed
  chat and discovery URLs carry no duplicated version segment;
- the runtime-manifest hash test;
- the default and no-default workspace checks and Clippy profiles;
- the tooling suite, which carries the milestone-identifier guard.

No live credentialed provider request is required, and no CI step contacts a
provider.

## 10. Risks and decision points

- A provider's documentation may expose several endpoint families. The entry
  must preserve protocol-specific surfaces instead of collapsing them into one
  base URL that loses semantics.
- A provider's documentation may be unavailable or contradictory. Leave the fact
  out, mark the entry unverified, and record the gap; never guess an endpoint.
- A provider may publish no model listing, or a listing shape that is not
  first-party. Discovery failure is non-destructive, so the entry ships with
  discovery not required and the uncertainty recorded, as the Fireworks
  deferral was.
- A provider may need a protocol family EggPool does not serve. That is a
  separate milestone with its own evidence, not an entry guess.
- If adding an entry would require a configuration leaf, a migration, a public
  API change, or a runtime owner, stop and register a separately scoped plan.

## 11. Completion definition

The roadmap closes when every bundled provider EggPool offers has a first-party
disposition for its base URL, auth shape, discovery endpoint, and declared
surfaces; when the roster asset, its id pin, its hash lock, and its published
surfaces agree with each other; when the composition evidence proves each
entry's upstream URLs; and when no medium-or-higher roster finding is
unresolved.

## 12. Milestone status

| Milestone | Status | Implementation plan | Closure record | Blockers |
|---|---|---|---|---|
| M001 — bundled provider defaults for OrcaRouter, OpenScale, and NeuralWatt | ready | `plans/implementation/provider-roster/001-bundled-provider-defaults-for-orcarouter-openscale-and-neuralwatt.md` | — | none |
| M002 — example-default endpoint and published-roster correction | closed | `plans/implementation/provider-roster/002-example-default-and-published-roster-correction.md` | `plans/closure/provider-roster/002-status.md` | none |
| M003 — additive protocol surfaces for MiniMax and DeepSeek | closed | `plans/implementation/provider-roster/003-additive-protocol-surfaces-for-minimax-and-deepseek.md` | `plans/closure/provider-roster/003-status.md` | none |
| M004 — bundled defaults for Meta Model API, Moonshot AI, and Z.ai | closed | `plans/implementation/provider-roster/004-bundled-defaults-for-meta-moonshot-and-zai.md` | `plans/closure/provider-roster/004-status.md` | none |
