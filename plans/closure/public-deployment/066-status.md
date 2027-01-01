# Public Deployment Milestone 066 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/066-model-info-refresh-lifecycle-and-console-truthfulness-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-66--model-info-refresh-lifecycle-configuration-and-console-truthfulness-corrective`

Repository baseline reviewed: `4b00027fefdfda05f3046a51034232495e5a82c4` (branch `feat-auto-20261227-6c81a78f`).

Implementation commits or pull requests:

- None — the implementation is in the working tree on branch `feat-auto-20261227-6c81a78f` relative to `4b00027fefdfda05f3046a51034232495e5a82c4`; no commit, stage, or push was performed.

## 1. Executive finding

Milestone 066 is closed. The persisted provider catalog is now the local model-info
producer in the shipped build: bounded materialization and configured-alias seeding
run after a successful startup catalog refresh and as a follow-up to each successful
generation-leased `catalog_refresh` callback, within `max_models_per_cycle`, with no
external HTTP fetch and no new scheduler or task. Canonical rows carry computed
`status`, `sparse`, and `next_refresh_at` values from supplied facts and configured
TTLs with the `provider_catalog.ttl_seconds` floor; read-time `stale` agrees with the
list filter without a migration; conflict and `manual_override` states and operator
facts/provenance survive every pass. `eggpool modelinfo refresh --provider-catalog-only`
now runs only the provider catalog refresh and reports zero canonical/alias counts,
while the unflagged full sweep keeps its explicit bounded behavior. The three
unconsumed `[model_info]` keys are tolerated and ignored in 0.9.0 with one secret-free
notice each and are named as no longer accepted after 0.9.1. Console states, templates,
architecture notes, and operator docs now state only the local lifecycle. No schema,
migration, public route, public fact, offering, palette, asset, script, or `/v1/models`
response changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Startup and leased catalog refresh materialize at most `max_models_per_cycle` missing/due rows and seed configured aliases, with no external HTTP request and no new task | `rust/src/operations/operator.rs:434`, `rust/src/db/domains/operator.rs:233`, `rust/src/server/mod.rs:1277`, `rust/src/task_supervisor.rs:898`, `rust/tests/model_info_lifecycle.rs` | pass | `model_info_lifecycle` 11 passed; `catalog_refresh` 10 passed; the full serial workspace suite passed 2,531 tests. Disabled, source-disabled, startup-disabled, zero-cap, zero-cadence, failure-isolation, and miss/due ordering cases pass. |
| Status, sparse, and next-refresh values are computed from supplied facts and configured TTLs with the provider-catalog floor; stale is derived at read time; conflict/manual states and operator facts/provenance survive | `rust/src/operations/operator.rs:434`, `rust/src/db/domains/operator.rs:233`, `rust/tests/model_info_lifecycle.rs` | pass | `automatic_pass_classifies_and_schedules_from_catalog_facts`, `read_time_stale_derivation_matches_list_filter_and_show`, `sparse_new_ttl_uses_accelerated_window_and_provider_catalog_floor`, and `conflict_and_manual_override_states_are_preserved_and_promoted` pass. |
| `--provider-catalog-only` updates only the provider catalog and skips canonical/alias work; the unflagged explicit full sweep still runs over bounded catalog rows and aliases regardless of automatic gates/TTL/cap | `rust/src/runtime.rs:1817`, `rust/src/runtime.rs:1822`, `rust/tests/model_info_lifecycle.rs` | pass | `modelinfo_refresh_flag_skips_canonical_and_alias_and_full_sweep_does_not` and `full_manual_sweep_ignores_automatic_gates_and_cap` pass; the frozen CLI matrix and `cli_contract` 7 passed. |
| The three retired keys load without error in 0.9.0, are never read, are omitted from serialization and reload classification, produce one secret-free notice each at startup and on `check-config`, and name 0.9.1 as the last accepted release | `rust/src/config.rs:162`, `rust/src/config.rs:171`, `rust/src/config.rs:181`, `rust/src/runtime.rs:3210`, `rust/src/runtime.rs:3266`, `rust/tests/retired_configuration_keys.rs` | pass | `retired_configuration_keys` 14 passed; `runtime_lifecycle_r005` 15, `r006` 10, `r007` 6 passed; observed compatibility fixture and disposition counts are pinned (200 dispositions, 135 restart-required, 65 live). |
| Console empty, disabled, not-yet-materialized, read-error, known-model-without-canonical-row, effective status/sparse, and next-refresh wording are distinct and truthful | `rust/src/server/dashboard/render/models.rs`, `tests/tooling/test_model_info_lifecycle.py`, `rust/src/server/dashboard/tests.rs` | pass | The lifecycle tooling guard (`test_the_lifecycle_wiring_and_console_states_are_present`) passes and the full tooling suite passed 1,044 tests (1 skipped). |
| Templates, architecture notes, operator docs, and `AGENTS.md` contain no active dead-key or external-fetcher claim; guards fail on deliberate reintroduction | `rust/config.example.toml`, `rust/config.sbc.example.toml`, `rust/config.local.example.toml`, `docs/deployment.md`, `docs/configuration.md`, `docs/live-config-rehash.md`, `docs/model-info-openrouter-debug.md`, `architecture/deep-dive-model-info.md`, `architecture/deep-dive-background.md`, `architecture/deep-dive-deployment.md`, `AGENTS.md`, `tests/tooling/test_model_info_lifecycle.py`, `tests/tooling/test_retired_configuration_keys.py`, `tests/tooling/test_model_info_supply.py` | pass | Deliberate-revert evidence is recorded in section 4; both guards were restored and pass. |
| Focused and full verification, strict Clippy in both profiles, no-default check/clippy, Ruff, pyright, tooling pytest, release-doc validation, and diff check pass as recorded | Section 4 | pass | All required commands ran and exited 0; `cargo deny` was not run because no dependency or feature changed. |
| No schema, migration, route, public fact, offering, palette, asset, script, or discovery change landed | `rust/assets/db/schema_manifest.json`, `rust/assets/runtime-manifest.json`, `rust/src/server/health.rs`, `rust/src/public_site.rs`, `rust/tests/public_site.rs` | pass | Schema head remains v91; the only runtime-asset manifest change is the re-locked SHA-256 of the two edited configuration templates; `/v1/models` and the public palette/asset set are unchanged. |

## 3. Production implementation evidence

- `rust/src/operations/operator.rs:434` owns the shared
  `run_automatic_model_info_lifecycle` pass; `rust/src/operations/operator.rs:462`
  keeps the explicit refresh sweep. The pass selects missing/due rows through
  `list_due_catalog_models_for_info` (`rust/src/db/domains/operator.rs:233`), merges
  inside the existing canonical write transaction, preserves operator fields,
  provenance, conflict markers, and `first_seen_at`, and classifies status/sparse/TTL
  with the provider-catalog floor.
- `rust/src/server/mod.rs:1277` invokes the shared pass after the startup catalog
  refresh under the startup gates; `rust/src/task_supervisor.rs:898` invokes the same
  pass in the generation-leased `catalog_refresh` callback under the leased
  generation's configuration and database. Failure is logged as a secret-free warning
  and isolated from startup, readiness, catalog refresh, routing, and requests.
- `rust/src/runtime.rs:1817` and `:1822` implement the `--provider-catalog-only`
  branch: only `refresh_catalog` runs and canonical/alias counts report zero.
- `rust/src/config.rs:162`, `:171`, and `:181` define the three retired-key
  constants and the `0.9.1` last-accepted release; `rust/src/runtime.rs:3210` and
  `:3266` report each present key once in the startup notice and `check-config` line
  without printing its value. Serialization and reload classification omit the keys.
- `rust/src/server/dashboard/render/models.rs` renders truthful disabled,
  source-disabled, not-yet-materialized, read-error, effective-status, sparse, and
  next-refresh states from the persisted rows and generation configuration.
- `rust/config.example.toml`, `rust/config.local.example.toml`,
  `rust/config.sbc.example.toml`, `rust/assets/runtime-manifest.json`,
  `docs/deployment.md`, `docs/configuration.md`, `docs/live-config-rehash.md`,
  `docs/model-info-openrouter-debug.md`, `architecture/deep-dive-model-info.md`,
  `architecture/deep-dive-background.md`, `architecture/deep-dive-deployment.md`,
  and `AGENTS.md` state the local-only lifecycle and retired-key boundary.
- The runtime-asset manifest re-locks `rust/config.example.toml` to
  `7ee2def125265c1665b842a9948dc9c7259f16d16d6d8d4103eb791a131d1ee7` and
  `rust/config.sbc.example.toml` to
  `5e24bce735401dacd506767bbc3d7723aaa4f2fbe833096088359bba5ed13652`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-test-state.XXXX); XDG_STATE_HOME="$TMPH/state" EGGPOOL_RUNTIME_DIR="$TMPH/runtime" cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test model_info_lifecycle -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- Formatting, strict default Clippy, no-default check, and strict no-default Clippy:
  exit 0.
- Full isolated serial workspace suite: 143 test binaries reported `test result: ok`;
  2,531 passed, 0 failed, 72 ignored; exit 0.
- Focused targets from the final tree: `model_info_lifecycle` 11 passed;
  `retired_configuration_keys` 14 passed; `runtime_lifecycle_r005` 15 passed;
  `runtime_lifecycle_r006` 10 passed; `runtime_lifecycle_r007` 6 passed;
  `catalog_refresh` 10 passed; `model_info_facts` 8 passed; `operations_o007`
  19 passed; `build_manifest` 4 passed.
- Tooling: Ruff format check (136 files formatted) exit 0; Ruff check exit 0;
  pyright 0 errors/0 warnings; full `pytest tests/tooling/` 1,044 passed, 1 skipped
  in 144.05s; `validate_release_docs.py` status pass over 7 documents at version
  0.9.0; `git diff --check` clean.
- Deliberate-revert demonstrations for M066 (captured during implementation):
  setting `# partial_ttl_s = 43200` to `259200` in `rust/config.example.toml` made
  `test_model_info_lifecycle.py` fail (1 failed, 3 passed), and adding
  `refresh_interval_s = 21600` under the active `[model_info]` table made the
  retired-key and lifecycle guards fail (2 failed, 13 passed). Both files were
  restored and the combined guards passed 15 tests.
- Verification findings fixed before closure: the first full-suite run exposed the
  runtime-asset manifest drift for the two edited configuration templates; both
  hashes were re-locked in `rust/assets/runtime-manifest.json`, `build_manifest`
  passed 4/4, and the rerun full suite passed. Workspace Clippy exposed a
  `clippy::type_complexity` tuple annotation in `rust/tests/model_info_lifecycle.rs`;
  it was replaced with the `CanonicalRowColumns` alias. The retired-key test's
  comma-count assertion was replaced with a one-line and per-key-once assertion so
  it does not miscount the internal commas of the formatted entries.
- `cargo deny` was not run; no dependency or feature changed. No other required
  command was skipped.

## 5. Invariant review

- No standalone scheduler or external fetcher exists; automatic model-info work rides
  the existing startup path and generation-leased `catalog_refresh` callback under
  the leased generation's configuration and database.
- Automatic work is bounded by `max_models_per_cycle`; a zero cap performs no
  automatic provider row work, and a failed model-info pass never blocks startup,
  catalog refresh, routing, or a request.
- Provider-catalog facts stay authoritative; operator facts, provenance,
  conflict/marker state, and hidden-benchmark overrides survive every automatic and
  manual merge.
- Status, sparse, and next-refresh values are computed from supplied facts and
  configured TTLs with the provider-catalog floor; read-time `stale` agrees with the
  list filter without a data migration.
- Operator reads remain bounded and secret-free; unknown capability stays distinct
  from unsupported; `/v1/models` gains no model-info field.

## 6. Failure and recovery review

- Startup and callback passes isolate model-info failure: the failure is logged as a
  secret-free warning and leaves startup readiness, the refreshed catalog result,
  routing, and requests unaffected; tests cover the failure path.
- The canonical merge runs inside the existing persistence transaction and re-reads
  the current row inside it, so a concurrent or failed pass cannot discard operator
  facts, provenance, conflict markers, or `first_seen_at`.
- Disabled, source-disabled, startup-disabled, zero-cap, and zero-cadence paths are
  covered as explicit no-work or gated paths rather than hidden failures.
- The console distinguishes read-error, disabled, source-disabled, zero-cap,
  not-yet-materialized, and stale states; no false external-refresh claim remains.
- Retired-key notices print each present key once without its value; config loading
  accepts existing files in the tolerance release.

## 7. Migration and compatibility review

- No schema or migration change landed: SQLite remains at v91 and the frozen
  PostgreSQL v87 baseline is untouched; `schema_manifest` tests and the full suite
  pass.
- The three retired keys remain parseable in 0.9.0 and are ignored without being read;
  they are omitted from serialization and reload classification, and the constants,
  notices, docs, and guards name 0.9.1 as the last accepted release. Unknown-key
  rejection remains the loader's existing behavior.
- The reload disposition fixture and pinned counts were updated to the observed values
  (200 dispositions, 135 restart-required, 65 live) and pass `runtime_lifecycle` tests.
- No CLI command, flag, default, output, or exit code changed; `--provider-catalog-only`
  is now honored at runtime as the existing frozen matrix already declares it.
- No public route, fact, offering, palette, asset, or script changed; rollback is a
  normal source revert with no data migration to undo.

## 8. Security review

- The automatic pass adds no network I/O, endpoint, credential path, or caller input;
  it reads the persisted provider catalog and existing configuration under the leased
  generation.
- Retired-key notices, console states, and docs are value-free and secret-free; no
  API key, prompt, raw body, or cache key enters rows or diagnostics.
- Persistence stays behind the typed database boundary with parameterized statements;
  no new raw SQL escaped `rust/src/db/`.
- Operator writes keep their existing audited service path; the console exposes no
  mutation on a read-only/public dashboard.

## 9. Documentation and operations

- Updated operator and architecture docs: `docs/deployment.md` (lifecycle/config
  paragraphs, retired keys), `docs/configuration.md`, `docs/live-config-rehash.md`,
  `docs/model-info-openrouter-debug.md`, `architecture/deep-dive-model-info.md`
  (lifecycle, status/TTL, operator paths), `architecture/deep-dive-background.md`,
  `architecture/deep-dive-deployment.md`, and `AGENTS.md`.
- Updated templates: `rust/config.example.toml`,
  `rust/config.local.example.toml`, `rust/config.sbc.example.toml`, and the
  hash-locked `rust/assets/runtime-manifest.json`.
- New guards: `tests/tooling/test_model_info_lifecycle.py` (4 tests) and the
  existing `tests/tooling/test_retired_configuration_keys.py` (11 tests) extended;
  `tests/tooling/test_model_info_supply.py` updated to the current merge anchors.
- Shared docs preserved M067's fact/provenance wording and M069's CLI block; the
  closure record, plan header, roadmap section 12 row/body, and registry are updated
  in this same change set.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | External model-info source settings remain parseable and inert by design; an enabled external source reports the inert-source notice and publishes nothing. | An operator expecting external enrichment sees no external facts until a future fetcher is approved. | None for M066; external fetchers stay deferred under ADR-0036. |
| low | The three retired keys are still tolerated and ignored through 0.9.1; their removal is a later cleanup. | Existing configuration files keep loading with one notice per present key. | None for M066; remove the tolerated keys at the documented 0.9.1 boundary. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 066 is closed. The local model-info lifecycle, truthful status/TTL and
console behavior, `--provider-catalog-only` runtime branch, retired-key tolerance,
and documentation/guard corrections are implemented and verified against the
acceptance criteria. Correctives M067, M068, and M069 are closed through their own
records; the public-deployment roadmap remains active for M010 (conditionally closed
on one operator-side billing run) and M008 (blocked on representative hardware).

## 12. Registry updates

`plans/registry.md`, the public-deployment roadmap, the implementation plan, and
this record are updated in the same change set: the dependency-ready Public
deployment M066 row reads `implemented` with a closed-through note; the
implementation plan header reads `Status: implemented`; the public-deployment
roadmap section 12 row reads `closed` with this record and a dash blocker; the
roadmap body states the closure; the registry's active public-deployment roadmap row
records M066–M069 as closed; and the recently-closed table gains the Public
deployment M066 row. No historical closure record is rewritten.
