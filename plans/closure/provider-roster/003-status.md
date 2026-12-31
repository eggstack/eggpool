# Provider Roster Milestone 003 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/provider-roster/003-additive-protocol-surfaces-for-minimax-and-deepseek.md`

Source subsystem roadmap:

- `plans/subsystems/provider-roster-roadmap.md#milestone-003--additive-protocol-surfaces-for-minimax-and-deepseek`

Repository baseline reviewed: `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`

Implementation commits or pull requests:

- None — no commit was created for this work. The implementation is in the uncommitted worktree on branch `feat/auto-20261227-6c81a78f` at baseline `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`.

## 1. Executive finding

Milestone 003 is complete. The two existing bundled profiles now expose every
protocol surface confirmed by first-party documentation, through the unchanged
provider ids, with no duplicated version segment and no runtime code change.

`minimax` now declares the API origin `https://api.minimax.io` with three
explicit wire surfaces: OpenAI Chat Completions at `/v1/chat/completions`
(Bearer), OpenAI Responses at `/v1/responses` (Bearer), and Anthropic Messages
at `/anthropic/v1/messages` (`x-api-key` plus `anthropic-version: 2023-06-01`).
The provider-level auth remains Bearer and the credential/header override is
scoped to the Anthropic Messages surface only. Model discovery is
`GET https://api.minimax.io/v1/models` and required. The previous Anthropic
Messages URL `https://api.minimax.io/anthropic/v1/messages` is unchanged.

`deepseek` keeps its `https://api.deepseek.com` base, declares OpenAI Chat
Completions at `/chat/completions` and Anthropic Messages at
`/anthropic/v1/messages`, both with Bearer auth and no required static header,
and keeps its `GET https://api.deepseek.com/models` discovery. No Responses
surface is declared because the reviewed first-party documentation did not
confirm one.

No new provider id was introduced by M003 and no other bundled profile was
edited by M003. In the same uncommitted change set, provider roster M004
appended `meta`, `moonshot`, and `zai` to the shared roster asset and its
registration points; that work is recorded in the sibling closure record
`plans/closure/provider-roster/004-status.md`. Existing status, probe, capability,
model-wire, and ordering facts are unchanged.

Pinned contract and operations tests now assert the exact composed URLs for all
five retained/added surfaces, the per-surface auth/header shape, the discovery
compositions, and the absence of duplicated version segments. The asset and
example configuration hashes are re-locked in `rust/assets/runtime-manifest.json`,
`docs/providers.md` and `rust/config.example.toml` state both protocol families
truthfully, and the publication guard passes. No credentials or live traffic were
used.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| MiniMax declares the documented Chat, Responses, and Anthropic Messages surfaces with exact paths and per-surface auth/headers | `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:241`, `rust/crates/eggpool-provider-profile/tests/contract.rs:456`, `rust/tests/operations_o004.rs:676`, `docs/providers.md:240` | pass | OpenAI Chat/Responses use Bearer with no extra headers; Messages overrides to `x-api-key` and `anthropic-version: 2023-06-01` |
| MiniMax keeps the Messages URL and composes discovery at `https://api.minimax.io/v1/models` | `rust/crates/eggpool-provider-profile/tests/contract.rs:456`, `rust/tests/operations_o004.rs:676`, `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:281` | pass | Exact URL assertions pass; discovery was corrected from the previous `/anthropic/v1/models` composition to the documented `/v1/models` |
| DeepSeek keeps the OpenAI Chat and discovery URLs and adds the documented Anthropic Messages surface | `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:809`, `rust/crates/eggpool-provider-profile/tests/contract.rs:456`, `rust/tests/operations_o004.rs:676`, `docs/providers.md:579` | pass | Chat `https://api.deepseek.com/chat/completions`, Messages `https://api.deepseek.com/anthropic/v1/messages`, discovery `https://api.deepseek.com/models`; both surfaces Bearer, no static header, no Responses surface |
| Every composed surface URL starts with its profile base URL and contains no duplicated version segment | `rust/crates/eggpool-provider-profile/tests/contract.rs:221`, `rust/tests/operations_o004.rs:676` | pass | Generic composition invariants plus explicit no-`//v1/v1`/`//v1//` loop for every retained and added surface |
| No new provider id, and ids/statuses/probes/capability metadata/model-wire hints/other profiles are unchanged by M003 | `rust/crates/eggpool-provider-profile/tests/contract.rs:32`, `rust/crates/eggpool-provider-profile/tests/contract.rs:456`, `git diff --stat`; §3 | pass | M003 edits only `minimax` and `deepseek`; provider roster M004 appends three new entries in the same worktree and is separately closed in `plans/closure/provider-roster/004-status.md` |
| Surface priorities and static headers are conservative and traced to evidence | `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:261`, §3 evidence matrix | pass | Priorities follow the existing contract convention (Chat/Messages 100, optional Responses 90); Anthropic version header appears only on MiniMax Messages |
| Published roster and example blocks agree with the asset and the publication guard passes | `docs/providers.md:240`, `docs/providers.md:320`, `docs/providers.md:579`, `docs/providers.md:623`, `rust/config.example.toml:778`, `rust/config.example.toml:1091`, `tests/tooling/test_provider_roster_publication.py:196` | pass | Guard checks bundled base URL and protocol agreement for both edited example blocks |
| Provider-templates and configuration-template manifest hashes match current bytes and `build_manifest` passes | `rust/assets/runtime-manifest.json:15`, `rust/assets/runtime-manifest.json:29`; `build_manifest` 4 passed | pass | Provider-templates `94b4183b620f6973ea0c2eafe351e20b7ebcd03c2a8349aa20e7bd66513fb928`; configuration-template `39bf47fdae5b066d6ae4e15789edcea67a23edc820df658fe7beece1800c7a4a`; no commit exists, so this is the current worktree bytes |
| No runtime, schema, migration, configuration leaf, wire codec, routing, quota, health, transport, or public HTTP surface change | `git diff --stat`; §5 | pass | Only docs, planning files, manifest, example template, roster asset, and tests changed; no `rust/src/` or schema/migration file changed |
| Required verification commands ran and passed | §4 | pass | Local worktree truth only; no CI run claimed |

## 3. Production implementation evidence

M003-owned production changes (combined worktree at baseline
`8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`, no commit):

- `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:241`–`:295`:
  MiniMax origin base, dual protocol list, three explicit wire surfaces with
  per-surface Anthropic auth/header, and `GET /v1/models` discovery.
- `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:809`–`:838`:
  DeepSeek dual protocol list and explicit Chat plus Anthropic Messages surfaces;
  base URL, discovery, probe, and status preserved.
- `rust/crates/eggpool-provider-profile/tests/contract.rs:426` and `:456`: derived
  surface coverage moved to `minimax-cn`; new
  `minimax_and_deepseek_declare_exact_reviewed_surfaces` locks every path, URL,
  auth mode, header, discovery endpoint, probe fact, and empty `model_wire`.
- `rust/tests/operations_o004.rs:313`, `:548`, `:676`: pinned presence list and
  composition/URL assertions updated for the new and retained surfaces and
  discovery endpoints.
- `rust/assets/runtime-manifest.json:15` and `:29`: provider-templates and
  configuration-template hashes re-locked.
- `docs/providers.md:240`–`:331`, `:579`–`:586`, `:623`–`:636`; `rust/config.example.toml:778`
  and `:1091`; `docs/transcoding.md:252`; `architecture/deep-dive-providers.md:49`:
  provider facts, examples, transcoding example, and MiniMax base-origin wording
  corrected.
- Planning: registry, source roadmap, and all three implementation plan headers
  updated; the asset's new M004 entries are recorded in the M004 closure.

Combined-worktree note: the shared asset, published roster, example file, manifest,
and roadmap also contain provider roster M004's appended entries and provider
roster M002's example/published-roster corrections. M003 introduces no new provider
id and does not edit any other bundled profile; the M004 delta is recorded in
`plans/closure/provider-roster/004-status.md`.

Per-provider first-party evidence matrix (review date 2026-12-30; docs-only, no
credential or live probe):

| Provider | Fact | First-party source | Value written | Disposition |
|---|---|---|---|---|
| MiniMax | API origin and protocol families | <https://platform.minimax.io/docs/guides/text-generation> and <https://platform.minimax.io/docs/api-reference/text-chat-openai> | base `https://api.minimax.io`; protocols `openai`, `anthropic` | confirmed; origin base lets both `/v1` and `/anthropic` surfaces compose; optional US host `api-us.minimax.io` is out of scope |
| MiniMax | OpenAI Chat Completions path and auth | <https://platform.minimax.io/docs/api-reference/text-chat-openai> | `POST /v1/chat/completions`, Bearer | confirmed |
| MiniMax | OpenAI Responses path and auth | <https://platform.minimax.io/docs/api-reference/responses-create> | `POST /v1/responses`, Bearer | confirmed |
| MiniMax | Anthropic Messages path, auth, and static header | <https://platform.minimax.io/docs/api-reference/text-chat-anthropic.md> | `POST /anthropic/v1/messages`, `x-api-key` header plus `anthropic-version: 2023-06-01` | confirmed; surface auth overrides provider Bearer; Messages URL unchanged |
| MiniMax | Model discovery | <https://platform.minimax.io/docs/api-reference/models/openai/list-models> | `GET /v1/models`, required `true` | confirmed; composes `https://api.minimax.io/v1/models`, correcting the old `/anthropic/v1/models` composition |
| MiniMax | Verification facts unchanged | Repository baseline asset and <https://platform.minimax.io/docs/guides/server-tools> | probe model `MiniMax-M3`, probe protocol `anthropic`, `require_models = true` | retained unchanged; no model-wire or capability edit |
| DeepSeek | API base and dual protocol families | <https://api-docs.deepseek.com/guides/anthropic_api/> | base `https://api.deepseek.com`; protocols `openai`, `anthropic` | confirmed; base unchanged so the existing `/v1`-less OpenAI URL is preserved |
| DeepSeek | OpenAI Chat Completions path and auth | <https://api-docs.deepseek.com/guides/anthropic_api/> | `POST /chat/completions`, Bearer | confirmed unchanged |
| DeepSeek | Anthropic Messages path, auth, and headers | <https://api-docs.deepseek.com/guides/anthropic_api/> and <https://api-docs.deepseek.com/api/create-message/> | `POST /anthropic/v1/messages`, Bearer, no static header | confirmed; no `anthropic-version` header added because the reviewed auth shape is Bearer; no Responses surface declared because first-party confirmation is absent |
| DeepSeek | Model discovery | <https://api-docs.deepseek.com/api/list-models.md> | `GET /models`, required `true` | confirmed unchanged; composes `https://api.deepseek.com/models` |
| DeepSeek | Verification facts unchanged | Repository baseline asset | probe model `deepseek-v4-flash`, probe protocol `openai`, `require_models = true` | retained unchanged; status remains `verified` |
| Both | Surface priorities and local profile flags | Repository profile contract convention; source-plan §6.1 | Chat 100, Responses 90, Messages 100; MiniMax status `experimental`, DeepSeek status `verified`; `recommended` flags unchanged | local ordering/config choices, not provider claims; no status or recommendation changed |

## 4. Verification executed

All commands were run locally in this worktree; Rust tests used serial execution
(`--test-threads=1`). No CI run is claimed.

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml -p eggpool-provider-profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o004 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test cli_contract -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- `cargo fmt --all -- --check`: pass.
- `cargo clippy --workspace --all-targets -- -D warnings`: pass.
- `cargo check --workspace --all-targets --no-default-features`: pass.
- `cargo clippy --workspace --all-targets --no-default-features -- -D warnings`: pass.
- `eggpool-provider-profile` focused suite: `contract` 17 passed, `opencode_go` 18 passed, `boundary` 4 passed, doctest 1 passed.
- `operations_o004`: 28 passed.
- `build_manifest`: 4 passed.
- `cli_contract`: 7 passed.
- Full workspace `--all-targets`: 2475 passed, 0 failed, 72 ignored across 140 suites.
- `ruff format --check` and `ruff check`: pass.
- `pyright scripts/`: 0 errors.
- Tooling suite: 1011 passed, 1 skipped.
- `validate_release_docs.py`: pass.
- `git diff --check`: pass.

Worktree note (unrelated test-only repair): `rust/tests/on_prem_global_budgets.rs:782`
changed the fixture's month-start expression from
`strftime('%Y-%m-01', 'now', '-1 month')` to
`date('now', 'start of month', '-1 month')`, because on the run date (2026-12-31 UTC)
SQLite normalized the former back to 2026-12-01 and failed
`global_window_projection_ignores_crossed_utc_boundaries`. This is a pre-existing
date-dependent fixture repair retained in the uncommitted worktree; it is not provider
roster production code and does not change runtime behavior. No `rust/src/` file is
modified.

## 5. Invariant review

Per source-plan §4:

- Existing provider ids, display names, category, region, status, recommended flag,
  probe model, and model capability hints remain unchanged: M003 changes only MiniMax's
  base/protocol/surface/discovery fields and DeepSeek's protocol/surface fields; the
  contract test asserts the probe facts and empty `model_wire` for both. No new
  provider id is introduced by M003; provider roster M004's new ids are separately closed.
- No credential material enters the asset, example, tests, or docs: per-surface auth
  shapes are names only; no key, token, or environment reference was added.
- Every declared surface URL composes under its profile base URL with no duplicated
  version segment: the generic composition invariant and the operations exact-case loop
  cover both profiles; MiniMax uses the origin base with full paths and DeepSeek keeps
  its `/v1`-less base.
- The existing MiniMax Anthropic Messages composed URL stays
  `https://api.minimax.io/anthropic/v1/messages`: exact contract and operations
  assertions pass.
- The existing DeepSeek OpenAI Chat Completions and discovery URLs stay
  `https://api.deepseek.com/chat/completions` and
  `https://api.deepseek.com/models`: exact assertions pass.
- A surface is declared only with first-party evidence for its path and credential-header
  shape: the §3 matrix records every value and its source; no guessed path or header is
  present and DeepSeek declares no unconfirmed Responses surface.
- No `model_wire` hint, `static_models` seed, probe model, or capability claim is added
  or changed: contract assertions cover the unchanged probe/capability facts and empty
  `model_wire`; no `static_models` diff exists for these profiles.
- No runtime, schema, migration, configuration leaf, routing, quota, health, transport,
  wire codec, catalog, or public HTTP surface changes: `git diff --stat` shows no
  `rust/src/` or schema/migration change.
- One editable roster asset; no second copy of provider facts: `docs/providers.md` and
  `rust/config.example.toml` are projections checked by the publication guard.

## 6. Failure and recovery review

The roster asset is compiled in; a rebuilt binary carries the new surfaces and a stale
binary keeps the old profile. No runtime reload path is added. No request, lock, task,
or durable state is touched, so there is no cancellation or contention surface. A stale
runtime-manifest hash fails `build_manifest`; a partially applied asset edit is caught
by the contract assertions and the manifest test in the same change set. If another
roster change edits the shared asset concurrently, the manifest hash must be recomputed
from the merged bytes rather than carried across.

## 7. Migration and compatibility review

No migration and no runtime schema change. Existing operator configurations are
independent of the bundled asset and are not rewritten; a previously generated provider
block remains valid. The MiniMax Anthropic Messages composed URL is unchanged. MiniMax
discovery changes from the old `/anthropic/v1/models` composition to the documented
`/v1/models`, affecting newly generated configurations as a correction. The bundled
MiniMax base URL changes from the Anthropic subpath to the origin so surfaces compose;
an existing operator block configured against the old base remains valid as its own
configuration, while the new template uses explicit surfaces. DeepSeek's base and
existing URLs are unchanged. New surfaces are additive; no existing surface, id,
status, probe, or capability is removed. The combined worktree's new M004 ids are a
separate additive change.

## 8. Security review

Secret-free throughout: auth shapes are reviewed from first-party documentation and
stored as modes/header names only; no real provider key, token, prompt, raw body, or
cache key appears in the asset, examples, tests, or this record. The MiniMax
`anthropic-version` static header and `x-api-key` override are scoped to the Anthropic
Messages surface so they are not sent on OpenAI requests; DeepSeek stays Bearer with no
static header. The contract parser's secret-reference rejection and embedded-data
secret-field tests pass in the focused suite. No new auth enforcement, privilege,
audit, or DoS surface is introduced; no live credentialed traffic was sent.

## 9. Documentation and operations

- `docs/providers.md`: MiniMax International section (lines 240–318), endpoint routing
  table (lines 320–331), DeepSeek provider-specific note (lines 579–586), and MiniMax
  troubleshooting guidance (lines 623–636) now state the dual-family surfaces, per-surface
  auth, discovery URL, and base-origin requirement.
- `rust/config.example.toml`: DeepSeek block (line 778) and MiniMax block (line 1091)
  show the matching protocols, base URLs, surfaces, and per-surface auth/header shape.
- `docs/transcoding.md:252`: the Anthropic-only upstream example now names Anthropic
  Direct rather than MiniMax International, which is no longer Anthropic-only.
- `architecture/deep-dive-providers.md:49`: the path-composition note now describes
  MiniMax's origin base with explicit `/v1/...` and `/anthropic/v1/...` surface paths.
- `rust/assets/runtime-manifest.json:15` and `:29`: both hashes re-locked after the
  asset and example edits.
- No operator action, diagnostic, or recovery procedure changes.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | MiniMax remains `experimental` and DeepSeek remains `verified`; no live credentialed request was run in this milestone. | Endpoint facts rest on first-party documentation; live key validation remains an operator verification step and MiniMax's production-use caution is preserved. | None for this milestone; live verification is explicitly out of scope and can be revisited later. |
| low | MiniMax's optional US host `api-us.minimax.io` is not bundled. | An operator targeting the US host must override `base_url` explicitly, as documented. | None for this milestone; regional variants are deferred. |

No medium-or-higher finding remains, and no corrective pass is required.

## 11. Roadmap disposition

Milestone closed, next dependency may proceed. Provider roster M003 is complete,
provider roster M002 and M004 are closed in the same worktree, and provider roster
M001 remains ready and unblocked; no blocked work was promoted by this closure. The
roadmap remains active solely because M001 is still ready.

## 12. Registry updates

Applied in the same uncommitted worktree (no commit exists): `plans/registry.md:145`
records the provider-roster subsystem row as M001 ready and M002–M004 implemented and
closed; `plans/registry.md:467` records M003 as implemented and closed through this
record; `plans/subsystems/provider-roster-roadmap.md:374` sets M003 to closed and links
`plans/closure/provider-roster/003-status.md`; the source implementation plan header at
`plans/implementation/provider-roster/003-additive-protocol-surfaces-for-minimax-and-deepseek.md:3`
reads `implemented`. The roadmap's current-state roster count is 26 after the provider
roster M004 additions.
