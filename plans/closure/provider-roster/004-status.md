# Provider Roster Milestone 004 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/provider-roster/004-bundled-defaults-for-meta-moonshot-and-zai.md`

Source subsystem roadmap:

- `plans/subsystems/provider-roster-roadmap.md#milestone-004--bundled-defaults-for-meta-model-api-moonshot-ai-and-zai`

Repository baseline reviewed: `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`

Implementation commits or pull requests:

- None — no commit was created for this work. The implementation is in the uncommitted worktree on branch `feat/auto-20261227-6c81a78f` at baseline `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`.

## 1. Executive finding

Milestone 004 is complete. Three new bundled provider profiles — `meta`,
`moonshot`, and `zai` — were appended to the single roster asset after the existing
entries, preserving order and every existing profile's facts. Each entry validates
through the shared contract, carries three first-party-confirmed protocol surfaces,
and uses conservative connection-only facts:

- `meta`: base `https://api.meta.ai/v1`; Chat Completions `/chat/completions`,
  Responses `/responses`, Anthropic Messages `/messages`; Bearer auth on all three;
  `GET /models` discovery under the base, `required = false`.
- `moonshot`: origin `https://api.moonshot.ai`; Chat Completions
  `/v1/chat/completions`, Responses `/v1/responses`, Anthropic Messages
  `/anthropic/v1/messages`; Bearer auth on all three; `GET /v1/models` discovery,
  `required = false`.
- `zai`: origin `https://api.z.ai`; Chat Completions
  `/api/paas/v4/chat/completions`, Responses `/api/v1/responses`, Anthropic Messages
  `/api/anthropic/v1/messages`; Bearer auth on all three; no `models_endpoint` declared
  because the reviewed first-party documentation published no model-listing endpoint, so
  the conventional default resolves `GET https://api.z.ai/models` with `required = false`.

All three are `status = "unverified"`, `category = "direct"`, `region = "global"`,
`recommended = false`, with no `probe_model`, `require_models = false`, no
`model_wire` hints, no `static_models` seeds, and no unconfirmed static headers.

Registration points moved with the entries: the pinned id set and focused conservative-fact
test in `rust/crates/eggpool-provider-profile/tests/contract.rs`, the presence list and
exact composed-URL/discovery assertions in `rust/tests/operations_o004.rs`, the
runtime-manifest hashes, the published Unverified Providers rows in `docs/providers.md`,
and the commented example blocks in `rust/config.example.toml`. `moonshot` and `zai`
left the example-only table; the roadmap's current-state roster count is 26. Existing
provider facts and ordering are unchanged relative to the post-M003 state in this same
worktree (M003's MiniMax/DeepSeek changes are separately closed in
`plans/closure/provider-roster/003-status.md`). No runtime, schema, configuration leaf,
route, or public surface changed, and no credential or live traffic was used.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `meta`, `moonshot`, and `zai` exist in the bundled asset, the pinned id set, the published roster, and the single-reader runtime paths | `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:897`, `:933`, `:968`; `rust/crates/eggpool-provider-profile/tests/contract.rs:32`; `rust/tests/operations_o004.rs:313`; `docs/providers.md:64` | pass | Readers consume the one asset: `eggpool connect list` via `rust/src/operations/config_mutation.rs:700` and `rust/src/runtime.rs:3461`, console picker `rust/src/server/dashboard/admin.rs:496`, member picker reads the same registry path; `cli_contract` passes |
| Each entry has a first-party disposition for base URL, per-surface auth, and discovery with source and review date | §3 matrix | pass | All facts reviewed 2026-12-30; unconfirmed discovery/probe facts are recorded as gaps rather than guessed |
| Exact composed surface URLs are asserted for every new entry and contain no duplicated version segment | `rust/crates/eggpool-provider-profile/tests/contract.rs:613`, `rust/tests/operations_o004.rs:676`, `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:914`–`:995` | pass | Nine exact surface URLs plus discovery compositions; the operations loop rejects `//v1/v1` and `//v1//` |
| Unknown facts stay unknown: conservative status, no inferred model-wire hints, no credential-dependent claim | `rust/crates/eggpool-provider-profile/tests/contract.rs:613` | pass | All three `unverified`; three surfaces each; empty `headers`, `model_wire`, `static_models`; no probe model; `require_models = false` |
| `provider-templates` and `configuration-template` manifest hashes match current bytes and `build_manifest` passes | `rust/assets/runtime-manifest.json:15`, `:29`; `build_manifest` 4 passed | pass | Hashes `94b4183b620f6973ea0c2eafe351e20b7ebcd03c2a8349aa20e7bd66513fb928` and `39bf47fdae5b066d6ae4e15789edcea67a23edc820df658fe7beece1800c7a4a`; no commit exists, so the test checked worktree bytes |
| Published roster and example blocks agree with the asset; example-only table no longer lists `moonshot` or `zai` | `docs/providers.md:71`, `:72`, `:73`, `:76`; `rust/config.example.toml:1031`, `:1248`, `:1274`; `tests/tooling/test_provider_roster_publication.py:196` | pass | Unverified section lists all three; example-only table holds the remaining eight; guard passes |
| Every existing provider's facts, id, status, and ordering are unchanged; no other bundled entry is edited by M004 | `git diff --stat`; `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:897`; §3 | pass | M004 appends only; the MiniMax/DeepSeek changes in the same worktree are M003's separately closed scope |
| No runtime, schema, migration, configuration leaf, public API, routing, quota, health, retry, transport, or catalog behavior changes | `git diff --stat`; §5 | pass | Only docs, planning files, manifest, example, roster asset, and tests changed; no `rust/src/` or schema/migration file changed |
| Required verification commands ran and passed | §4 | pass | Local worktree truth only; no CI run claimed |

## 3. Production implementation evidence

M004-owned production changes (combined worktree at baseline
`8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`, no commit):

- `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml:897`–`:1000`:
  appended `meta`, `moonshot`, and `zai` with the reviewed connection facts and
  conservative flags; no existing entry edited by M004.
- `rust/crates/eggpool-provider-profile/tests/contract.rs:32` extends the pinned id set;
  `:613` adds `new_bundled_providers_carry_reviewed_conservative_facts` covering base
  URLs, protocols, status/category/region/recommended, three surfaces per entry, Bearer
  auth, empty headers/model-wire/static models, probe absence, discovery endpoints, and
  Z.ai's absent `models_endpoint`.
- `rust/tests/operations_o004.rs:313` extends the presence list; `:676` asserts every
  exact composed surface URL and discovery endpoint and rejects duplicated version
  segments for all three providers.
- `rust/assets/runtime-manifest.json:15` and `:29`: both hashes re-locked after the
  asset and example edits.
- `docs/providers.md:64`–`:74`: Unverified Providers rows for `meta`, `moonshot`,
  and `zai`; `:588`, `:596`, `:605`: provider-specific notes; `:76`–`:92`:
  example-only table now excludes `moonshot` and `zai`.
- `rust/config.example.toml:1031` (Z.ai), `:1248` (Meta), `:1274` (Moonshot):
  commented blocks now agree with the bundled base URL, protocols, and surfaces.
- Planning: registry, roadmap current-state count and status table, and the implementation
  plan header updated.

Combined-worktree note: the shared asset, published roster, example file, manifest, and
roadmap also contain provider roster M003's MiniMax/DeepSeek surface changes and provider
roster M002's example/published-roster corrections. Those are recorded in their own
closure records; M004's delta is the three appended entries and their registration
points. The asset's ordering is unchanged for all prior ids.

Per-provider first-party evidence matrix (review date 2026-12-30; docs-only, no
credential or live probe):

| Provider | Fact | First-party source | Value written | Disposition |
|---|---|---|---|---|
| Meta Model API | Base URL | <https://dev.meta.ai/docs/api-reference> and <https://dev.meta.ai/docs/protocols> | `https://api.meta.ai/v1` | confirmed |
| Meta Model API | Protocol families and surface paths | <https://dev.meta.ai/docs/protocols> and <https://dev.meta.ai/docs/api-reference> | protocols `openai`, `anthropic`; Chat `/chat/completions`, Responses `/responses`, Messages `/messages` | confirmed; all compose under the `/v1` base |
| Meta Model API | Auth shape per surface | <https://dev.meta.ai/docs/api-reference> and <https://dev.meta.ai/docs/protocols> | Bearer across all three; no additional static header | confirmed |
| Meta Model API | Model discovery | <https://dev.meta.ai/docs/api-reference/models/list-models> | `GET /models` under the base, `required = false` | endpoint confirmed; optional and not required because no live verification/probe is available |
| Meta Model API | Probe model, status, category, region, recommended | Repository baseline conventions; source-plan §6.1 | no probe model; `unverified`; `direct`; `global`; `recommended = false` | no exact API probe model named in reviewed facts; conservative entry; no region variant claimed |
| Moonshot AI | Base URL | <https://platform.kimi.ai/docs/api/overview> | `https://api.moonshot.ai` | confirmed; origin base shared by OpenAI and Anthropic surfaces |
| Moonshot AI | Protocol families and surface paths | <https://platform.kimi.ai/docs/api/overview> and <https://platform.kimi.ai/docs/api/messages> | protocols `openai`, `anthropic`; Chat `/v1/chat/completions`, Responses `/v1/responses`, Messages `/anthropic/v1/messages` | confirmed |
| Moonshot AI | Auth shape per surface | <https://platform.kimi.ai/docs/api/overview> | Bearer across all three; no additional static header | confirmed |
| Moonshot AI | Model discovery | <https://platform.kimi.ai/docs/api/list-models> | `GET /v1/models`, `required = false` | endpoint confirmed; optional and not required because no live verification/probe is available |
| Moonshot AI | Probe model, status, category, region, recommended | Repository baseline conventions; source-plan §6.1 | no probe model; `unverified`; `direct`; `global`; `recommended = false` | no exact API probe model named in reviewed facts; conservative entry; no region variant claimed |
| Z.ai | Base URL and plan boundary | <https://docs.z.ai/api-reference/introduction.md>, <https://docs.z.ai/llms.txt>, and <https://docs.z.ai/devpack/tool/claude.md> | `https://api.z.ai` | confirmed for the general API; GLM Coding Plan base `/api/coding/paas/v4` is a separate key/plan variant and out of scope |
| Z.ai | Protocol families and surface paths | <https://docs.z.ai/api-reference/introduction.md>, <https://docs.z.ai/llms.txt>, and <https://docs.z.ai/guides/llm/glm-5.3> | protocols `openai`, `anthropic`; Chat `/api/paas/v4/chat/completions`, Responses `/api/v1/responses`, Messages `/api/anthropic/v1/messages` | confirmed; all compose under the origin base |
| Z.ai | Auth shape per surface | <https://docs.z.ai/devpack/notice/api-key-management.md> and <https://docs.z.ai/api-reference/introduction.md> | Bearer across all three; no additional static header | confirmed |
| Z.ai | Model discovery | <https://docs.z.ai/api-reference/introduction.md> and <https://docs.z.ai/llms.txt> | no `models_endpoint` declared; conventional default resolves `GET /models` (`https://api.z.ai/models`), `required = false`, `require_models = false` | gap recorded: reviewed docs published no model-listing endpoint, so none was guessed |
| Z.ai | Probe model, status, category, region, recommended | Repository baseline conventions; source-plan §6.1 | no probe model; `unverified`; `direct`; `global`; `recommended = false` | no exact API probe model named in reviewed facts; conservative entry; no region variant claimed |
| All three | Surface priorities | Repository profile contract convention; source-plan §6.1 | Chat 100, Responses 90, Messages 100 | local ordering/config choice, not a provider claim |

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

- One editable roster asset: the three entries live only in
  `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml`; docs and
  example blocks are projections checked by the publication guard.
- Existing provider ids, base URLs, statuses, protocols, and ordering are unchanged:
  M004 appends after `alibaba` at lines 897, 933, and 968; the MiniMax/DeepSeek changes
  in the same worktree are provider roster M003's separately closed scope.
- New ids are stable `meta`, `moonshot`, `zai`; `moonshot` and `zai` retain the ids
  used by the previous example-only blocks, so an operator's hand-written block keeps a
  valid shape.
- Every base URL is absolute `http(s)` without a trailing slash; every surface path is
  absolute with no unresolved placeholder; every composed URL starts with its base URL
  and carries no duplicated version segment: contract composition invariants and the
  operations exact-case loop pass.
- Every declared surface, auth mode, path, and discovery fact has first-party evidence;
  unknown facts stay unknown: the §3 matrix records every row and the Z.ai discovery
  omission; contract test `:613` asserts conservative facts and Z.ai's absent
  `models_endpoint`.
- Auth modes stay within the contract vocabulary: all three use `bearer`; no
  unconfirmed static header is added.
- No credential material, secret reference, prompt, raw body, or cache key enters the
  asset, examples, tests, or docs: the contract's secret-reference rejection and
  embedded-data tests pass.
- No `model_wire` hint, `static_models` seed, capability claim, or `recommended = true`
  flag is added without review evidence: contract test `:613` asserts them empty/false.
- No runtime, schema, migration, configuration leaf, routing, quota, health, retry,
  transport, wire codec, catalog, or public HTTP surface changes: `git diff --stat`
  shows no `rust/src/` or schema/migration change.
- No live provider traffic, credentialed probe, or CI network call: tests parse the
  committed file and synthetic fixtures only.

## 6. Failure and recovery review

The roster asset is embedded at compile time; a rebuilt binary carries the new entries
and a stale binary keeps the previous roster. No runtime reload path is added. A stale
runtime-manifest hash fails `build_manifest`; a half-written asset is caught by the
pinned id set and contract assertions in the same change set. Existing instances are
unaffected until an operator adds a provider block for one of the new ids; no
configuration is rewritten, and provider blocks are already classified `Live` by the
existing reload policy, so no reload key or classification changes. The connect wizard's
existing mutation path classifies the transition before an atomic replace; a failed
wizard run leaves the previous configuration intact. No concurrency, cancellation, or
contention surface is touched.

## 7. Migration and compatibility review

No migration, schema, configuration leaf, or runtime behavior change. Existing provider
ids and entries are unchanged; `moonshot` and `zai` keep their ids and gain bundled
defaults, and an operator who hand-wrote either block keeps a valid block shape where
its base URL and protocol family match the reviewed entry; any differing operator block
remains valid as its own configuration. Adding a new id does not affect an existing
configuration: a provider id absent from the roster is an ordinary operator-configured
provider block, and that stays true. The manifest hashes are content locks, not
compatibility surfaces. The published roster grows by three rows and the example-only
table shrinks by two; no published field name or shape changes.

## 8. Security review

Secret-free throughout: the three entries carry base URLs, paths, auth modes, and
priority values only; the contract parser rejects secret-reference fields, and the
focused suite's secret-field and embedded-data tests pass. Auth shapes were reviewed
from first-party documentation without handling any real credential; no provider probe
or live request was made. No new authentication enforcement, privilege, audit, or DoS
surface is introduced, and the publication guard reads only file content already
present in the repository.

## 9. Documentation and operations

- `docs/providers.md:64`–`:74`: Unverified Providers rows for `meta`, `moonshot`,
  and `zai`; provider-specific notes at `:588`, `:596`, and `:605`; example-only
  table at `:76`–`:92` no longer lists `moonshot` or `zai`.
- `rust/config.example.toml:1031` (Z.ai), `:1248` (Meta), and `:1274` (Moonshot):
  commented configuration-shape blocks agree with the bundled asset's base URL,
  protocols, and surfaces, with placeholder credentials only.
- `rust/assets/runtime-manifest.json:15` and `:29`: roster-asset and
  example-template hashes re-locked.
- `plans/subsystems/provider-roster-roadmap.md` current-state roster count updated to
  26 and the status table links this record.
- `architecture/deep-dive-providers.md` repeats no roster count or provider list that
  this milestone changes; its MiniMax path-composition wording update belongs to
  provider roster M003.
- No operator action, diagnostic, or recovery procedure changes.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | All three entries ship `unverified` with no probe model and no live credentialed request; Meta and Moonshot discovery is declared optional. | Operators must verify keys and model availability themselves; status promotion and probe seeding require future live evidence. | None for this milestone; live verification and probe-model seeding are explicitly deferred. |
| low | Z.ai's reviewed first-party documentation published no model-listing endpoint, so `models_endpoint` is omitted and discovery falls back to the conventional `GET /models` path with `required = false`. | Catalog refresh may not populate a Z.ai catalog from listing until a documented endpoint is confirmed; discovery failure is non-destructive. | None for this milestone; revisit if first-party documentation publishes a listing endpoint. |

No medium-or-higher finding remains, and no corrective pass is required.

## 11. Roadmap disposition

Milestone closed, next dependency may proceed. Provider roster M004 is complete,
provider roster M002 and M003 are closed in the same worktree, and provider roster
M001 remains ready and unblocked; no blocked work was promoted by this closure. The
roadmap remains active solely because M001 is still ready.

## 12. Registry updates

Applied in the same uncommitted worktree (no commit exists): `plans/registry.md:145`
records the provider-roster subsystem row as M001 ready and M002–M004 implemented and
closed; `plans/registry.md:468` records M004 as implemented and closed through this
record; `plans/subsystems/provider-roster-roadmap.md:375` sets M004 to closed and links
`plans/closure/provider-roster/004-status.md`; the source implementation plan header at
`plans/implementation/provider-roster/004-bundled-defaults-for-meta-moonshot-and-zai.md:3`
reads `implemented`. The roadmap current-state roster count is 26 providers.
