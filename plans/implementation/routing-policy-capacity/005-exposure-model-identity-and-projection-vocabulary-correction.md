# Routing Policy and Capacity Milestone 5 — Exposure, model identity, and integration projection vocabulary correction

Status: implemented

Repository baseline: `3ac4f8b8bc77f1907418eafa52209cce2abc3394`

Corrective pass over:

- `plans/implementation/routing-policy-capacity/001-policy-store-and-exposure-modes.md`
- `plans/closure/routing-policy-capacity/001-status.md`
- `plans/implementation/routing-policy-capacity/004-policy-enforcement-and-projection-correction.md`
- `plans/closure/routing-policy-capacity/004-status.md`

Source roadmap:

- `plans/subsystems/routing-policy-capacity-roadmap.md#12-milestone-status` (Milestone 5)

Long-term requirements:

- `plans/000-long-term-specification.md` — deterministic, load-based selection; generation-owned execution; single SQLite gate
- `plans/001-terminology-and-domain-model.md` — provider, account, and model identity
- `plans/002-long-term-roadmap.md` — sustaining work preserves a working proxy and current compatibility

Applicable ADRs:

- None for the projection and qualification work packages. Work package A stops for an ADR if the chosen disposition removes or re-authorizes `models.expose_mode`, because the configuration schema is a public contract.

Primary class: capability

## 1. Objective

Make one model-id vocabulary authoritative per deployment: the ids
`GET /v1/models` publishes are the ids the agent-configuration projection
writes into Codex and OpenCode, the operator-facing configuration stops
presenting a second inert exposure vocabulary as if it were live, and a
provider-qualified id round-trips without a silent reinterpretation.

## 2. Why this milestone is ready

No hard dependency. M001 landed the v69 store, the revision snapshot, the
enablement gate, and the exposure projection; M004 corrected its pair order,
snapshot capture, and acceptance evidence, and is closed. The interface
dependencies are stable: `RoutingPolicySnapshot`, `ModelPolicySnapshot`,
`ModelCatalogCache::snapshot`, and the portable projection types in
`rust/crates/eggpool-client-config/`.

An independent routing and exposure audit at baseline `3ac4f8b8` found three
distinct defects in the id surface. This milestone is their corrective pass.
It adds no migration, no policy capability, and no new wire surface.

### Why earlier verification missed these

- The two projections were tested in isolation. `/v1/models` tests asserted
  the consolidated and separate exposure modes; integration tests asserted
  `collapse_models` shapes. No test compared the id space of one deployment
  across both surfaces, so a coherent disagreement read as two passes.
- `models.expose_mode` is accepted by validation and classified `Live` for
  reload. Both facts are true, and both were tested. Nothing asked whether any
  runtime consumer reads the value, so "parses and reloads" was recorded as
  "works".
- `parse_model_provider` was exercised with provider-qualified ids and with
  slash-bearing model ids whose final segment is not a configured provider.
  No fixture made the two vocabularies collide, so the split-first order was
  never observable as a choice.

## 3. Current implementation evidence

- **Dead configuration vocabulary.** `rust/src/config.rs:178` declares
  `models.expose_mode` with default `"union"` (`rust/src/config.rs:190`) and
  accepts exactly `union`, `intersection`, `healthy_union`
  (`rust/src/config.rs:1709-1712`). `rust/src/config_reload_policy.rs:739`
  classifies it `Live`. A repository grep finds no other reader: the field is
  parsed, validated, and reload-classified, and nothing consumes it.
- **Live exposure vocabulary.** `rust/src/db/routing_policy.rs:13-18` defines
  `ExposureMode { Consolidated, Separate }` with `Consolidated` as the default;
  the v69 singleton row is load authority (`rust/src/db/routing_policy.rs:79-83`)
  and is written only through `RoutingPolicyService::set_exposure_mode`
  (`rust/src/routing_policy.rs:196`). Consumers are the discovery projection
  (`rust/src/coordinator/endpoints.rs:586-608`), the authorized projection,
  and the admin page (`rust/src/server/dashboard/admin.rs:451,484-489`).
  `models.expose_mode` and `ExposureMode` are therefore two vocabularies for
  one operator-facing word, and only the second is live.
- **Second id-space authority.** `rust/src/operations/integrations.rs` builds
  the agent projection from `config.models.collapse_models`, not from the
  effective exposure mode: the branch at `rust/src/operations/integrations.rs:2069`
  chooses either canonical ids from `list_models` or per-pair ids from
  `list_provider_models`, `model_from_provider` renders `model/provider`, and
  `merge_static_models` repeats the same shape decision for static models.
  With repository defaults (`collapse_models = false`,
  `rust/src/config.rs:183-195`) and the default exposure mode
  (`Consolidated`), `/v1/models` (`rust/src/server/mod.rs:1308`) publishes
  `gpt-x` while Codex and OpenCode are configured with `gpt-x/openai`.
- **Unqualified element.** `rust/src/catalog/cache.rs:1377-1391` splits a
  requested id at its final slash whenever the suffix is a configured provider
  id, before any exact-model check. A model whose own id ends in `/openai`,
  `/anthropic`, or any configured provider id is silently reinterpreted as
  `<base>` on that provider.
- **Config example.** `rust/config.example.toml:70` still ships
  `expose_mode = "union"` with no note that the value has no runtime effect.

## 4. Invariants that must not regress

- `GET /v1/models` keeps the OpenAI-compatible shape `{object: list, data:
  [{id, object, owned_by, name}]}` and performs no refresh, probe, or health
  mutation.
- A `(provider, model)` pair disabled by policy is absent from discovery on
  every surface and refused by selection on chat, streaming, compact,
  embeddings, and the selector dispatch.
- Admission resolves exactly one `RoutingPolicySnapshot` per request and
  shares that `Arc` with the selector dispatch; an edit cannot change a
  decision already made.
- An unreadable policy store still fails every inference surface closed with
  the typed `RoutingPolicyUnavailable` outcome.
- Selection stays deterministic, load-based, and free of I/O inside the
  selection lock; no new migration and no change to the v69 row set.
- Public `FiniteRequest` and `CompactAdmittedRequest` shapes are unchanged.
- No credential, prompt, raw body, or cache key enters a projection,
  diagnostic, or audit row.

## 5. Scope

### In scope

- Ownership of the exposure vocabulary: one authoritative value, one
  documented meaning, and a guard that keeps a second authority from
  reappearing unnoticed.
- The agent-configuration projection id shape, including the Codex catalog
  and the authenticated integration profile.
- Qualified-id resolution order and its diagnostic.
- `rust/config.example.toml`, `docs/agent-configuration.md`, the routing and
  integrations deep dives, and `CHANGELOG.md`.

### Explicitly out of scope

- Milestones 2 and 3 (per-model ranks and windows; concurrency caps, queue,
  and time-based overflow). This plan adds no rank, window, or capacity
  column and no admission queue.
- Model-policy authorization semantics, budget enforcement, alias semantics,
  and the dashboard layout.
- New protocols or wire surfaces, including the Gemini question owned by
  Request Admission and Wire Milestone 10.
- Removing `collapse_models` outright. It stays parseable until the
  disposition is decided with an ADR.

## 6. Required production changes

**Exposure vocabulary.** Exactly one value drives discovery. The plan's
default is to keep `models.expose_mode` parseable for configuration
compatibility, document it as accepted-but-inert since v69, name
`/routing/policy` and the v69 singleton as the live control, and add a guard
that fails if production code starts reading it again. Making it live again or
removing it is an ADR decision and stops this work package.

**Projection authority.** The agent projection selects its id shape from the
same effective exposure mode that discovery uses. Consolidated mode emits one
entry per canonical id with conservative aggregation across providers
(`aggregate_projections` semantics: minimum known limits, intersected
capabilities, unknown stays unknown). Separate mode emits one `model/provider`
entry per enabled pair. `collapse_models` remains the pre-policy fallback only
if no policy snapshot is available, and is documented as legacy.

**Qualified-id resolution.** The exact catalog id wins over the final-slash
split when both interpretations are possible, and an id that resolves through
the split must be able to say so. Keep the change inside the existing
resolution boundary; do not add a second parser.

## 7. Ordered work packages

### Work package A — Retire the second exposure vocabulary (polish)

Intent: an operator can no longer read one vocabulary in configuration and
govern the other in the database without being told.

Required changes: annotate `rust/config.example.toml` at the
`expose_mode` line; state both vocabularies and the live owner in
`architecture/deep-dive-routing.md` and `docs/agent-configuration.md`; add a
tooling guard under `tests/tooling/` that asserts no production module outside
`rust/src/config.rs` and `rust/src/config_reload_policy.rs` reads
`models.expose_mode`, and that the live vocabulary is exactly
`consolidated|separate`.

Acceptance evidence: the guard fails when a reader is injected into
`rust/src/routing/` or `rust/src/operations/`, and passes on the committed
tree; the config example names the live control; no behavior change.

### Work package B — One projection authority for agent clients (capability)

Intent: what `/v1/models` publishes is what Codex and OpenCode are configured
with, in both exposure modes.

Required changes: thread the effective exposure mode into
`rust/src/operations/integrations.rs` and the portable projection inputs;
build consolidated entries through the existing conservative aggregation and
separate entries through the per-pair path; keep the static-model merge and
operator overrides identical in both modes; keep the integration-profile
content hash deterministic so `ETag` and revision change only when the
projection changes.

Acceptance evidence: a deployment with one canonical model on two providers
and `collapse_models = false` produces identical id sets from `/v1/models`,
the Codex catalog, the OpenCode renderers, and the profile API in each mode;
a heterogeneous alias aggregates to the conservative intersection, not the
union; `--check`/`--sync` still converge without rewriting an unchanged file.

### Work package C — Unambiguous qualified-id resolution (capability)

Intent: a model id is never silently reinterpreted because its last segment
happens to match a provider id.

Required changes: prefer an exact catalog id over the split; when the split is
taken for a string that is also a known model id, record the interpretation in
the existing bounded routing metadata rather than inventing an error path;
keep `provider_model` parsing bounded and allocation-free on the ordinary
path.

Acceptance evidence: with a provider named `openai` and a model literally
named `acme/openai`, a request for `acme/openai` reaches model `acme/openai`;
a request for `gpt-x/openai` still pins provider `openai`; a request for
`gpt-x/vendor` with no such provider stays a model id and fails on the
catalog, not on a provider mismatch.

### Work package D — Documentation and operator truth (polish)

Intent: the shipped documents describe the shipped behavior.

Required changes: correct `rust/config.example.toml`, the routing and
integrations deep dives, `docs/agent-configuration.md`, and add a
`CHANGELOG.md` entry that names the id-shape consequence for existing
clients.

Acceptance evidence: `uv run python scripts/validate_release_docs.py` passes;
no document still presents `models.expose_mode` as the live mode.

## 8. Failure, cancellation, restart, contention semantics

- An unreadable policy store keeps failing discovery closed exactly as today;
  the projection must never degrade into an empty model list that reads as
  authoritative.
- A mode change is visible to the next request; a request already admitted
  keeps the snapshot it resolved, so `/v1/models` and a concurrent inference
  request may briefly disagree. That is the existing revision semantics and
  must not be "fixed" by re-reading the store per surface.
- A reload of `integrations.advertise_base_url` stays `Live` and does not
  change the projection id shape.
- Cancellation during projection construction leaves no partially written
  client file: the existing atomic-write and ownership-manifest rules are
  unchanged.

## 9. Compatibility and migration

- Both id forms resolve today, so an existing Codex or OpenCode configuration
  keeps working across the upgrade. The visible change is that the projection
  may advertise a different id shape than before; the integration-profile
  revision and `ETag` change with it, and `--sync` converges once.
- No schema change. `models.expose_mode` values stay accepted during the
  deprecation window; `collapse_models` stays parseable.
- Removing either key, or making either authoritative again, requires an ADR
  for the public configuration contract and is out of scope here.

## 10. Required tests

- `tests/tooling/` guard for exposure-vocabulary ownership (new).
- `rust/tests/operations_o004.rs` (or a focused sibling) for both projection
  modes, canonical aggregation, and static-model merge parity.
- `rust/tests/routing_policy_enforcement.rs` for the qualified-id collision and
  the exact-id preference.
- `rust/tests/routing_policy.rs` for mode-change visibility and unchanged
  `/v1/models` shape.
- Existing `rust/tests/on_prem_admin_ui.rs` and `rust/tests/embeddings_api.rs`
  for the disabled-pair invariants after the projection change.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy_enforcement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o004 -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `rust/config.example.toml` — `[models]` exposure annotation.
- `architecture/deep-dive-routing.md` — exposure vocabulary ownership.
- `architecture/deep-dive-integrations.md` — projection id shape and its
  authority.
- `docs/agent-configuration.md` — which ids a client receives.
- `CHANGELOG.md` — operator-facing note.

## 13. Acceptance criteria

- One documented exposure vocabulary governs discovery, and no configuration
  key is presented as live while nothing reads it.
- `/v1/models`, the Codex catalog, the OpenCode renderers, and
  `/api/integrations/v1/profile` publish the same id set for the same
  deployment and the same mode.
- A model id that ends in a configured provider id resolves to the model, not
  to a provider, and the choice is observable in bounded routing metadata.
- `/v1/models` response shape, disabled-pair enforcement, one-snapshot-per-request,
  and the fail-closed 503 are unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: the chosen disposition for
`models.expose_mode` removes the key or makes it authoritative (ADR); the
projection change requires a new public type in `eggpool-client-config` that
changes the portable contract; a shipped client's accepted id shape cannot be
covered by documentation and a one-time `--sync`; the exact-id preference
turns out to change an already-published id meaning; or the work expands into
ranks, windows, or capacity.

## 15. Closure evidence required

- Before/after id sets for both modes across all four surfaces on one
  deployment fixture, plus the aggregation case.
- The injected guest reader that fails the vocabulary guard, and the passing
  run on the committed tree.
- The qualified-id collision fixture and its resolution.
- Full matrix results with the no-default shape, labeled local versus CI
  truthfully.
- Confirmation that no migration was added and no v69 row changed shape.

## 16. Handoff notes

- Rust tests run serial (`--test-threads=1`); strict Clippy is `-D warnings`
  with no baseline allowlist.
- The worktree carries four untracked `artifacts/` directories that are not
  part of this plan.
- `operations/integrations.rs` is the EggPool adapter; the portable policy
  lives in `rust/crates/eggpool-client-config/`. Do not move projection policy
  across that boundary.
- The exposure singleton is v69 and immutable; do not add a migration to
  change a default.
