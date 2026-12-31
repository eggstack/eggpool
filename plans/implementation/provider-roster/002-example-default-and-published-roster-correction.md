# Provider Roster Milestone 002 — Example-default endpoint and published-roster correction

Status: implemented

Repository baseline: `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`

Source roadmap:

- `plans/subsystems/provider-roster-roadmap.md#milestone-002--example-default-endpoint-and-published-roster-correction`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative`
- `plans/000-long-term-specification.md#4-protocol-and-compatibility`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
- `plans/002-long-term-roadmap.md#phase-1--transport-and-admission-hardening-sustaining`

Applicable ADRs:

- None required. The bundled roster is reviewed bootstrap metadata; this milestone changes example/documentation text and adds a repository guard. It adds no runtime owner, durable dependency, authentication semantics, generation boundary, or public compatibility contract.

Primary class: polish

## 1. Objective

Correct the confirmed stale base URLs in the popular-provider example defaults, make `docs/providers.md` agree with the bundled roster asset's provider groupings and status vocabulary, publish the example-only provider set as a distinct non-bundled category, and add a tooling guard that fails when the bundled asset, the published roster, and the example configuration drift apart.

## 2. Why this milestone is ready

- No hard dependency. The shared provider-profile contract is closed and stable, the bundled roster asset and its readers are in place, and this milestone changes no bundled provider facts.
- The two example-default endpoint defects are settled by current first-party provider documentation (reviewed 2026-12-30), not by a credential or live probe.
- `rust/config.example.toml` is a commented operator template and is already pinned by `rust/assets/runtime-manifest.json`; its hash lock is a repository-maintained guard, not a runtime surface.
- The remaining work is one bounded pass over three text areas (one example configuration, one documentation file, one new tooling test) plus the hash re-lock.
- No schema, configuration leaf, route, protocol, dependency, or runtime behavior changes.

## 3. Current implementation evidence

- `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml` holds the single editable roster asset: 23 bundled profiles. Its status values in use are `verified`, `experimental`, and `unverified` (for example `gemini-native` is `experimental` and `custom-compatible` is `unverified`).
- `docs/providers.md` currently lists `gemini-native` and `custom-compatible` under **Verified Providers**, while the asset marks them `experimental` and `unverified`. Its status-definition table has no `experimental` row, and its Experimental Providers table lists only `minimax` and `minimax-cn`.
- `rust/config.example.toml` carries 28 commented provider blocks. Ten ids are example-only and absent from the bundled asset, the published roster, `eggpool connect list`, and the provider pickers: `zai`, `novita`, `generalcompute`, `neuralwatt`, `ollama-cloud`, `cerebras`, `sambanova`, `hyperbolic`, `featherless`, and `moonshot`.
- **Novita defect:** the example block sets `base_url = "https://api.novita.ai/openai"`. First-party documentation uses `https://api.novita.ai/openai/v1` (including `GET /openai/v1/models`). With the default `/chat/completions` surface the example composes a URL missing the version segment.
- **Hyperbolic defect:** the example block sets `base_url = "https://api.hyperbolic.xyz/v1"`. First-party documentation now uses `https://api.hyperbolic.ai/inference/v1` and explicitly warns against `api.hyperbolic.xyz` (and `api.hyperbolic.ai/v2`) for inference.
- `rust/assets/runtime-manifest.json` pins the `configuration-template` entry for `rust/config.example.toml` with exact identity; `rust/tests/build_manifest.rs` fails until the hash is re-locked.
- No existing tooling guard compares the bundled asset's status groups with `docs/providers.md`, or the example-only provider ids and base URLs with `rust/config.example.toml`.

First-party sources reviewed on 2026-12-30:

- Novita API reference: <https://docs.novita.ai/api-reference/api-reference-overview>
- Hyperbolic documentation: <https://www.hyperbolic.ai/docs/overview/about.md> and <https://www.hyperbolic.ai/docs/inference/quickstart>

## 4. Invariants that must not regress

- One editable roster asset. No second copy of bundled provider facts is introduced, and this milestone does not edit the bundled asset.
- No credential material, real provider key, token, environment reference, prompt, raw body, or cache key appears in the plans, examples, tests, or closure record.
- Every bundled provider id, base URL, protocol, status, and category is byte-identical to the baseline.
- The published roster in `docs/providers.md` agrees with the asset for every bundled id and its status group.
- The example-only table describes exactly the ids that are present in `rust/config.example.toml` and not bundled; those blocks remain commented examples, never an instance's active configuration.
- No runtime, schema, migration, configuration leaf, reload classification, DNS/network call, or public HTTP surface changes.
- Tests must not contact a provider, require a credential, or scrape the web.
- The manifest hash is derived from the committed bytes and no tracked file is left with a stale lock.

## 5. Scope

### In scope

- Review the base URL of every example-only provider block against first-party documentation and record the source and review date; correct the two confirmed defects and any additional confirmed mismatch in the same pass.
- Reconcile `docs/providers.md` provider groupings and status definitions with the bundled asset, and add a clearly non-bundled example-only provider table.
- Add one tooling guard for the asset/documentation/example agreement.
- Re-lock `rust/assets/runtime-manifest.json` for `rust/config.example.toml` (and for any other edited pinned file).
- Update the roadmap/registry planning state for this milestone as part of implementation handoff and closure.

### Explicitly out of scope

- Adding, removing, renaming, or changing any bundled provider entry (the roster additions are separate milestones).
- Adding a provider id, changing a bundled provider's base URL or status, or moving an example-only block into the bundled roster.
- Any provider transport, routing, quota, health, catalog, wire codec, schema, migration, configuration leaf, route, or public surface change.
- Any live credentialed probe, CI network call, provider SDK, or new provider protocol.
- Editing canonical long-term documents or accepted ADRs.

## 6. Required production changes

### 6.1 `rust/config.example.toml`

- Novita: set the commented base URL to `https://api.novita.ai/openai/v1`.
- Hyperbolic: set the commented base URL to `https://api.hyperbolic.ai/inference/v1`.
- Keep the blocks commented, keep placeholder keys, keep the existing provider ids, and adjust only comments that would otherwise state a false endpoint fact.
- Where first-party docs distinguish endpoint families (for example Z.ai's general API endpoint versus its GLM coding-plan endpoint, or SiliconFlow's regional hosts), keep the reviewed default and state the distinction in the block's comment instead of inventing a second bundled default.

### 6.2 `docs/providers.md`

- Align the Provider Status Definitions with the bundled vocabulary: `verified`, `experimental`, and `unverified`; explain that an example-only block marked `live-verification-required` is not a bundled profile.
- Move `gemini-native` to the Experimental Providers table and `custom-compatible` to an Unverified Providers table (or an equivalently explicit unverified section). Keep each bundled id in exactly one table, matching the asset status.
- Add an **Example-only providers (not bundled)** section listing the ten ids above with their reviewed base URLs and a statement that they are not returned by `eggpool connect list` or either provider picker until a later roster milestone.
- Keep the published roster's existing columns, links, and local anchors intact; update only the facts this milestone corrects.

### 6.3 `tests/tooling/test_provider_roster_publication.py`

Add one pure-file guard (no network, no credentials) that:

- parses the bundled asset (`tomllib` or an equivalent existing parser pattern) and reads each bundled id and its `status`;
- parses the roster tables in `docs/providers.md` and asserts every bundled id appears exactly once, in the section matching its asset status;
- extracts the commented example provider blocks from `rust/config.example.toml` and asserts the example-only id set exactly equals the ids in the documentation's example-only table;
- asserts each example-only table base URL equals the matching example block's base URL;
- for any example block whose id is bundled, asserts its base URL equals the bundled asset base URL;
- reports the offending provider id and file in its failure message so a future stale endpoint or status drift fails the ordinary tooling suite.

### 6.4 `rust/assets/runtime-manifest.json`

Re-lock the pinned hash for `rust/config.example.toml` after the edit. If `docs/providers.md` is not pinned, leave it untouched. `rust/tests/build_manifest.rs` is the gate.

## 7. Ordered work packages

### Work package A — Verify the example defaults and correct the endpoint facts

Intent: settle the reviewed base URL for every example-only block before changing published text.

Required changes: review the ten example-only providers against first-party documentation; record provider, source, review date, value, and disposition in the closure evidence; apply only confirmed base-URL/comment corrections to `rust/config.example.toml`. Do not invent a URL for a provider whose documentation is unavailable or contradictory; record the gap and leave that fact out of the statement where it cannot be supported.

Acceptance evidence: a ten-row evidence matrix in the closure record, with the two known defects corrected and every remaining value disposed.

### Work package B — Reconcile the published roster

Intent: make the documentation's status groups and example-only category agree with the source of truth.

Required changes: section 6.2 only.

Acceptance evidence: `docs/providers.md` has one matching section per bundled status, contains the example-only table with the exact reviewed base URLs, and no bundled id is listed under a contradictory status.

### Work package C — Add the publication drift guard

Intent: keep the three surfaces from drifting back after this pass.

Required changes: section 6.3.

Acceptance evidence: the new tooling test passes on the corrected tree and fails when a deliberate mutation changes a bundled status group or an example-only base URL (the implementation may record the deliberate mutation check in its notes, then restore the tree).

### Work package D — Re-lock the manifest and verify

Intent: keep the repository hash lock truthful.

Required changes: section 6.4, then the focused verification commands below.

Acceptance evidence: `rust/tests/build_manifest.rs` passes; the tooling suite passes; the closure record lists the commands actually run.

### Work package E — Planning state

Intent: keep the roadmap and registry truthful.

Required changes: update the roadmap's milestone status row and the registry's provider-roster row when the milestone becomes active, closing, or closed, and record the closure record path.

Acceptance evidence: registry and roadmap links resolve; the milestone-identifier and plan-status tooling guards pass.

## 8. Failure, cancellation, restart, contention semantics

- This milestone changes compiled-in nothing and runtime-active nothing: the example file is commented, the documentation is static, and the guard is a test. No request, process, lease, lock, or task is involved.
- A stale manifest hash fails `build_manifest` rather than shipping silently. A half-applied edit set is caught by the guard (example URL versus documentation) and by the manifest test (example bytes).
- If another change edits `rust/config.example.toml` concurrently, the manifest re-lock must be recomputed from the merged committed bytes; do not carry an old hash across.
- There is no cancellation, restart, or contention surface.

## 9. Compatibility and migration

- No migration, schema, configuration leaf, or runtime behavior change.
- The bundled roster asset is unchanged, so `eggpool connect list`, the console picker, the member picker, and every composed provider URL are unchanged.
- Example-only blocks remain commented examples; no instance reads them and no existing operator configuration is rewritten.
- The manifest hash changes for `rust/config.example.toml`. That is a content lock, not a compatibility surface.
- The documentation's provider grouping changes are documentation-only; the bundled ids and their display names do not change.

## 10. Required tests

- `tests/tooling/test_provider_roster_publication.py` — new asset/docs/example agreement guard, including the status-group mapping and example-only base-URL equality.
- `tests/tooling/test_plan_status_consistency.py` and `tests/tooling/test_milestone_identifiers.py` — planning documents remain consistent.
- `rust/tests/build_manifest.rs` — the re-locked configuration-template hash matches the committed `rust/config.example.toml` bytes.
- Existing tooling tests that read `rust/config.example.toml` — they must continue to parse the example after the comment/URL corrections.
- No Rust source or bundled-asset test is changed by this milestone; if implementation discovers a needed edit under `rust/src/` or `rust/tests/`, stop and register the expansion rather than widening this pass.

## 11. Required verification commands

```bash
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

If any file under `rust/src/` or `rust/tests/` is edited, run the full Rust gate instead of only the focused manifest target:

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

Rust tests run serial (`--test-threads=1`). The closure record states exactly which commands ran.

## 12. Documentation updates

- `rust/config.example.toml` — corrected Novita and Hyperbolic base URLs; comments aligned with reviewed facts.
- `docs/providers.md` — status vocabulary and section placement corrected; example-only provider table added.
- `plans/subsystems/provider-roster-roadmap.md` and `plans/registry.md` — milestone status and closure links after implementation.
- `architecture/deep-dive-providers.md` — update only if it repeats the roster status grouping or example-only set; do not invent a new roster statement there.

## 13. Acceptance criteria

- Novita's example base URL is `https://api.novita.ai/openai/v1`; Hyperbolic's is `https://api.hyperbolic.ai/inference/v1`; every remaining example-only base URL has a recorded first-party disposition.
- `docs/providers.md` places every bundled provider under the section matching its asset status, defines the asset's status vocabulary, and lists exactly the ten example-only providers as non-bundled.
- The new tooling guard fails on a deliberate status-group or example-URL mutation and passes on the corrected tree.
- `rust/assets/runtime-manifest.json` matches the committed `rust/config.example.toml` bytes and `build_manifest` passes.
- No bundled provider id, base URL, protocol, status, or category changed; no runtime, schema, configuration leaf, route, or public surface changed.
- The verification commands in section 11 pass for the scope actually touched.

## 14. Stop conditions

Stop and report rather than improvise when:

- A provider's first-party documentation is unavailable, contradictory, or does not settle its base URL; record the gap and do not guess an endpoint.
- Correcting an example requires changing the bundled asset or a provider's status or id; that is a different milestone.
- The tooling guard would need network access, credentials, or a provider probe; it must stay pure-file.
- A needed change reaches `rust/src/`, a runtime configuration schema, a wire surface, or a public surface; register that expansion separately.
- A hash lock or manifest entry cannot be updated consistently; report the mismatch instead of leaving a stale lock.
- A canonical invariant or accepted ADR is contradicted by repository evidence.

## 15. Closure evidence required

Create `plans/closure/provider-roster/002-status.md` containing:

- the implementation commit(s);
- a requirement-to-evidence matrix for every acceptance criterion, using the closure template's result vocabulary;
- the ten-provider example-default evidence matrix with source, review date, value, and disposition;
- the commands run and their results, labelled local or CI truth; no unrun command;
- invariant and security review: no credential material, no bundled-asset change, no runtime/schema/config-leaf/public-surface change, no live network;
- documentation and hash-lock evidence: the corrected tables and the re-locked manifest value;
- unresolved findings with severities and dispositions;
- the disposition: `closed` only when every criterion is supported and no critical or high finding remains unresolved;
- registry and roadmap updates, and the unblock audit.

## 16. Handoff notes

- Baseline is `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7` on `feat/auto-20261227-6c81a78f`; confirm the tree is current before editing.
- Do not edit `_provider_profiles.toml` in this milestone; M003/M004 own asset changes.
- `rust/config.example.toml` is pinned; re-lock it in the same change set as its edit.
- Rust tests are serial (`--test-threads=1`).
- Keep the docs and example changes small and evidence-labelled; do not add provider credentials or speculative URLs.
