# Provider Roster Milestone 002 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/provider-roster/002-example-default-and-published-roster-correction.md`

Source subsystem roadmap:

- `plans/subsystems/provider-roster-roadmap.md#milestone-002--example-default-endpoint-and-published-roster-correction`

Repository baseline reviewed: `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`

Implementation commits or pull requests:

- None — no commit was created for this work. The implementation is in the uncommitted worktree on branch `feat/auto-20261227-6c81a78f` at baseline `8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`.

## 1. Executive finding

Milestone 002 is complete. The two confirmed example-default defects are corrected in
`rust/config.example.toml`: Novita now composes `https://api.novita.ai/openai/v1` and
Hyperbolic now composes `https://api.hyperbolic.ai/inference/v1`. Every one of the ten
example-only providers was reviewed against first-party documentation (2026-12-30) and
the review matrix is recorded in §3.

`docs/providers.md` now defines the bundled status vocabulary (`verified`,
`experimental`, `unverified`), explains that `live-verification-required` is an
example-only marker rather than a bundled profile status, moves `gemini-native` to the
Experimental section and `custom-compatible` to the Unverified section, and publishes
an Example-Only Providers (Not Bundled) table.

`tests/tooling/test_provider_roster_publication.py` is a pure-file guard (no network,
no credentials) that checks bundled status-section membership, example-only set equality,
example-only base URLs, and bundled example base URL/protocol agreement, naming the
offending provider id and file on failure. Its self-tests construct a moved status row
and a mutated Novita URL and assert both are rejected.

The unchanged set of facts is the only subtlety: ten ids were example-only at the
baseline, and provider roster M004 promoted `moonshot` and `zai` to bundled entries in
the same uncommitted change set. The final published example-only table therefore holds
eight ids (the ten reviewed ids minus the two promoted ones), and the guard computes the
example-only set as example blocks minus bundled ids so it stays exact in both states.

The `configuration-template` hash in `rust/assets/runtime-manifest.json` is re-locked
to the current `rust/config.example.toml` bytes and `build_manifest` passes. No
credential and no live provider traffic were used.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Novita and Hyperbolic example base URLs match first-party documentation | `rust/config.example.toml:1078`, `rust/config.example.toml:1228`, §3 matrix, `tests/tooling/test_provider_roster_publication.py:196` | pass | Reviewed 2026-12-30; both blocks remain commented examples with placeholder keys |
| Every remaining example-only base URL has a recorded first-party disposition | §3 ten-row matrix; sources listed there | pass | Ten ids reviewed; eight remain example-only after provider roster M004 promoted `moonshot` and `zai` |
| `docs/providers.md` defines the asset status vocabulary and places each bundled id under its asset status | `docs/providers.md:5`, `docs/providers.md:18`, `docs/providers.md:46`, `docs/providers.md:64`, `tests/tooling/test_provider_roster_publication.py:196` | pass | Current asset: 19 verified, 3 experimental, 4 unverified; every id appears in exactly one matching section |
| Example-only table equals the commented example blocks that are not bundled | `docs/providers.md:76`, `tests/tooling/test_provider_roster_publication.py:196`, `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml` | pass | Final eight ids match the guard's set difference; the ten-row review records the two ids promoted by provider roster M004 |
| Guard is pure-file and reports the offending provider id and file | `tests/tooling/test_provider_roster_publication.py:1`–`:235` | pass | Uses `tomllib` and file reads only; no network, credentials, or provider probes |
| Guard rejects deliberate status-group and example-URL drift | `tests/tooling/test_provider_roster_publication.py:213`, `tests/tooling/test_provider_roster_publication.py:223`; focused tooling run 3 passed | pass | Drifted views are constructed in-test; the committed worktree files are restored/unchanged |
| `configuration-template` manifest hash matches the example configuration bytes and `build_manifest` passes | `rust/assets/runtime-manifest.json:29`; `build_manifest` 4 passed | pass | Hash `39bf47fdae5b066d6ae4e15789edcea67a23edc820df658fe7beece1800c7a4a`; no commit exists, so the manifest test checked the current worktree bytes |
| M002 changes no bundled provider fact; no runtime, schema, configuration leaf, migration, route, or public surface changes | `git diff --stat`; §3 and §5 | pass | M002 itself adds no asset edit; the asset delta in the combined worktree belongs to provider roster M003 and M004 (separately closed); no `rust/src/` file changed |
| Registry and roadmap planning state updated and planning guards pass | `plans/registry.md:145`, `plans/registry.md:466`, `plans/subsystems/provider-roster-roadmap.md:373`, `plans/implementation/provider-roster/002-example-default-and-published-roster-correction.md:3` | pass | Plan header is `implemented`; status table is `closed` and links this record; full tooling suite passed |
| Required verification commands ran and passed | §4 | pass | Local worktree truth only; no CI run claimed |

## 3. Production implementation evidence

M002-owned production changes (combined worktree at baseline
`8dcb53d4eb3deb0bd3095b718e09f0dcc85872e7`, no commit):

- `rust/config.example.toml`: corrected the commented Novita base URL at line 1078
  and the commented Hyperbolic base URL at line 1228; aligned the surrounding endpoint
  comments; kept every example block commented with placeholder credentials.
- `docs/providers.md`: added the `verified` / `experimental` / `unverified`
  status definitions and the example-only marker explanation at lines 5–16; moved
  `gemini-native` to Experimental (line 62) and `custom-compatible` to Unverified
  (line 74); published the Example-Only Providers (Not Bundled) table at lines 76–92.
- `tests/tooling/test_provider_roster_publication.py` (235 lines): the pure-file
  agreement guard and its status-group/example-URL drift self-tests.
- `rust/assets/runtime-manifest.json:29`: re-locked the `configuration-template`
  hash for `rust/config.example.toml`.
- Planning: `plans/registry.md` and the source roadmap updated; the other body files
  in this worktree also carry provider roster M003/M004 changes and are recorded in
  their own closure records rather than here.

Combined-worktree note: `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml`
is edited in this worktree by provider roster M003 (MiniMax/DeepSeek surfaces) and
provider roster M004 (three appended entries). M002 does not edit the bundled asset.
Likewise, the final `docs/providers.md` and `rust/config.example.toml` include
M003/M004 additions; the M002-owned changes above remain the status vocabulary,
section placement, example-only table/category, corrected Novita/Hyperbolic URLs, guard,
and configuration-template re-lock.

Example-only provider evidence matrix (review date 2026-12-30 for every row; prior
value is the baseline example value, final value is the published example value):

| Provider | ID | First-party source | Prior → final value | Disposition |
|---|---|---|---|---|
| Novita AI | `novita` | <https://docs.novita.ai/api-reference/api-reference-overview> | `https://api.novita.ai/openai` → `https://api.novita.ai/openai/v1` | corrected; first-party OpenAI-compatible base includes `/v1` |
| Hyperbolic | `hyperbolic` | <https://www.hyperbolic.ai/docs/overview/about.md> and <https://www.hyperbolic.ai/docs/inference/quickstart> | `https://api.hyperbolic.xyz/v1` → `https://api.hyperbolic.ai/inference/v1` | corrected; first-party inference base moved to `api.hyperbolic.ai/inference/v1` |
| GeneralCompute | `generalcompute` | <https://docs.generalcompute.com/api-keys> | `https://api.generalcompute.com/v1` unchanged | confirmed unchanged |
| NeuralWatt | `neuralwatt` | <https://docs.neuralwatt.com/integrations/overview> | `https://api.neuralwatt.com/v1` unchanged | confirmed unchanged |
| Ollama (cloud) | `ollama-cloud` | <https://docs.ollama.com/api/introduction> and <https://docs.ollama.com/cloud/api> | `https://ollama.com/v1` unchanged | confirmed unchanged |
| Cerebras | `cerebras` | <https://inference-docs.cerebras.ai/resources/openai> | `https://api.cerebras.ai/v1` unchanged | confirmed unchanged |
| SambaNova Cloud | `sambanova` | <https://docs.sambanova.ai/docs/en/get-started/api-keys-urls> | `https://api.sambanova.ai/v1` unchanged | confirmed unchanged |
| Featherless AI | `featherless` | <https://featherless.ai/docs/api-overview-and-common-options> | `https://api.featherless.ai/v1` unchanged | confirmed unchanged |
| Moonshot AI | `moonshot` | <https://platform.kimi.ai/docs/api/overview> | `https://api.moonshot.ai` unchanged | example value confirmed; promoted to bundled by provider roster M004 in the same worktree |
| Z.ai | `zai` | <https://docs.z.ai/api-reference/introduction> | `https://api.z.ai` unchanged | example value confirmed; promoted to bundled by provider roster M004 in the same worktree |

The final example-only table therefore contains the eight ids that are not bundled:
`novita`, `generalcompute`, `neuralwatt`, `ollama-cloud`, `cerebras`,
`sambanova`, `hyperbolic`, and `featherless`.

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

- One editable roster asset: M002 adds no second copy of provider facts; `docs/providers.md`
  and `rust/config.example.toml` remain projections checked against the asset by the guard.
- No credential material: the example blocks keep existing placeholder keys; the guard,
  docs, tests, and this record contain no real key, token, environment reference, prompt,
  raw body, or cache key.
- No bundled provider fact changed by M002: the asset has no M002 edit; the combined
  worktree's asset delta is provider roster M003's reviewed MiniMax/DeepSeek surfaces and
  provider roster M004's appended entries, each separately closed.
- Published roster agrees with the asset: the guard asserts every bundled id appears in
  exactly its asset-status section and rejects non-bundled ids in bundled sections.
- Example-only table describes exactly example blocks not bundled: final set of eight
  matches the guard's set difference; the ten-row review records the two promoted ids.
- No runtime, schema, migration, configuration leaf, reload classification, DNS/network
  call, or public HTTP surface change: `git diff --stat` shows docs, planning files,
  the example template, the manifest, the roster asset, and tests only; no `rust/src/`
  change.
- Tests are pure-file: the tooling guard uses `tomllib` and file reads only; no network,
  credential, or web scrape.
- Manifest hash is derived from the current bytes: `build_manifest` passes against the
  re-locked `configuration-template` hash.

## 6. Failure and recovery review

The milestone adds no asynchronous or runtime behavior: the example file is commented,
the documentation is static, and the guard is a test. A stale manifest hash fails
`build_manifest` rather than shipping silently; a half-applied docs/example edit is
caught by the publication guard's set/URL comparisons. If another change edits
`rust/config.example.toml` concurrently, the manifest hash must be recomputed from the
merged bytes. There is no request, process, lease, lock, task, cancellation, restart, or
contention surface.

## 7. Migration and compatibility review

No migration, schema, configuration leaf, or runtime behavior change. M002 introduces no
bundled roster change, so `eggpool connect list`, the provider pickers, and every
composed provider URL are unaffected by M002 itself; the combined worktree's asset
changes are the separately closed provider roster M003/M004 scope. Example-only blocks
remain commented examples and no existing operator configuration is rewritten. The
manifest hash is a content lock, not a compatibility surface. Documentation grouping
changes alter no bundled id or display name.

## 8. Security review

The change is secret-free: the reviewed URLs and table rows carry no credentials, the
example blocks retain placeholder values already present at baseline, and the guard
reads only base URLs, protocols, statuses, and provider ids. Failure messages name the
provider id and file without emitting secret material. No new authentication enforcement,
privilege, DoS, audit, or network surface is introduced; no live provider request was
made.

## 9. Documentation and operations

- `docs/providers.md`: status definitions, section placement, and the Example-Only
  Providers (Not Bundled) table; all existing roster columns and anchors are preserved.
- `rust/config.example.toml`: corrected Novita and Hyperbolic base URLs and aligned
  example comments; blocks remain commented configuration-shape examples.
- `tests/tooling/test_provider_roster_publication.py`: publication drift guard.
- `rust/assets/runtime-manifest.json`: re-locked `configuration-template` hash.
- `architecture/deep-dive-providers.md` did not repeat the roster status grouping or
  example-only set, so M002 adds no roster statement there; its MiniMax origin-base
  wording update belongs to provider roster M003.
- No operator action, diagnostic, or recovery procedure changes.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Example-only base URLs are reviewed against first-party documentation only; no live credentialed probe was run. | Operators copying an example block still verify access with their own key, and the table keeps the example-only verification marker. | None for this milestone; live verification is explicitly deferred and out of scope. |

No medium-or-higher finding remains, and no corrective pass is required.

## 11. Roadmap disposition

Milestone closed, next dependency may proceed. Provider roster M002 is complete, provider
roster M003 and M004 are closed in the same worktree, and provider roster M001 remains
ready and unblocked; no blocked work was promoted by this closure. The roadmap remains
active solely because M001 is still ready.

## 12. Registry updates

Applied in the same uncommitted worktree (no commit exists): `plans/registry.md:145`
records the provider-roster subsystem row as M001 ready and M002–M004 implemented and
closed through the closure records; `plans/registry.md:466` records M002 as implemented
and closed through this record; `plans/subsystems/provider-roster-roadmap.md:373` sets
M002 to closed and links `plans/closure/provider-roster/002-status.md`; the source
implementation plan header at
`plans/implementation/provider-roster/002-example-default-and-published-roster-correction.md:3`
reads `implemented`. The roadmap's current-state provider count is 26 after the
provider roster M004 additions.
