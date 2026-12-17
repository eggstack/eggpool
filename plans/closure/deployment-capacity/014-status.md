# Deployment Capacity Milestone 014 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/014-upstream-fan-in-accounting.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-14--upstream-physical-fan-in-accounting`

Repository baseline reviewed: `595db2e4` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- None yet — the implementation and this record are uncommitted working-tree
  changes on top of `595db2e4`. The commit that carries them also carries the
  roadmap and registry rows.

## 1. Executive finding

The declared-public capacity prerequisite now counts the physical upstream
pool topology instead of multiplying every enabled account by
`max_connections`. One shared direct pool contributes once when any enabled
account resolves no proxy, and each enabled account whose proxy resolves
contributes its own pool; disabled accounts and unresolved proxy references
contribute no proven pool. The check takes the largest single provider and
never sums across providers. The threshold stays 64, the error variant and
secret-free wording stay bounded, `check-config` and startup call the same
owner, and `local` and inherited postures remain unchanged.

The deliberately visible compatibility consequence is that an explicitly
declared `public` configuration with several unproxied accounts sharing one
pool below 64 connections is now refused; a previously passing declaration
was relying on overstated arithmetic. No grandfathering path was added.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Count the direct pool once and one pool per proxied enabled account | `rust/src/deployment.rs:504` | pass | `physical_pool_count` checks enabled accounts only, calls `resolve_account_proxy_url` once per enabled account, counts `Ok(Some)` as one proxied pool, `Ok(None)` as one shared direct pool, and `Err` as zero. |
| Take the largest provider's physical fan-in, never a provider sum | `rust/src/deployment.rs:524` | pass | Saturating multiply by `max_connections`, `max()` over providers, zero when no provider has a pool. |
| Use the corrected count at the public prerequisite | `rust/src/deployment.rs:537` | pass | `check_capacity_prerequisites` compares `largest_physical_upstream_fan_in` against `PUBLIC_MIN_UPSTREAM_FAN_IN` and keeps the existing error variant. |
| Threshold stays 64; wording names physical sharing | `rust/src/deployment.rs:371` | pass | `CAPACITY_FAN_IN_PREREQUISITE` states the shared direct pool and per-proxied-account pool rule without naming accounts, proxy URLs, or environment values. |
| Match `ProviderClientPool::from_config` | `rust/src/deployment.rs:1224` | pass | `the_physical_pool_count_matches_the_client_pool_topology` uses the existing `ProviderClientPool::snapshot()` parity surface for direct-only, proxied-only, mixed, and disabled-account shapes. |
| Two direct accounts at 32 are refused; 64 or two proxied pools at 32 accepted | `rust/src/deployment.rs:979`, `rust/src/deployment.rs:1015`, `rust/src/deployment.rs:1023`, `rust/src/deployment.rs:1035` | pass | Also covers disabled accounts (`:1048`), one-provider max (`:1082`), no enabled account (`:1117`), and unresolved proxy (`:1144`). |
| `check-config` and serve agree on acceptance and refusal | `rust/tests/capacity_posture.rs:380`, `rust/tests/capacity_posture.rs:423` | pass | Direct-only shortfall refused by both surfaces; proxied pair accepted by both; a capacity refusal does not hide the owning configuration error (`:447`). |
| `local` and inherited postures unchanged | `rust/src/deployment.rs:943`, `rust/src/deployment.rs:966` | pass | The prerequisite runs only for an explicitly declared public posture; existing deployment-profile tests pass. |
| No transport, pool, protocol, config leaf, or schema change | Section 3 | pass | Only the pure counting and prerequisite projection changed; no client-pool construction changed. |
| Full verification matrix and documentation | Section 4; Section 9 | pass | Matrix green; guide and config template updated. |

## 3. Production implementation evidence

- `rust/src/deployment.rs:504` adds `physical_pool_count`, pure and synchronous.
  It filters to enabled accounts, calls the existing
  `Config::resolve_account_proxy_url` owner once per enabled account, counts a
  resolvable proxy as one pool, records at most one shared direct pool, and
  treats an unresolved reference as contributing nothing.
- `rust/src/deployment.rs:524` adds `largest_physical_upstream_fan_in`, which
  multiplies each provider's pool count by its configured `max_connections`
  with saturating arithmetic and takes the maximum across providers.
- `rust/src/deployment.rs:537` replaces the account-multiplied value in
  `check_capacity_prerequisites`. The error variant
  `DeploymentProfileError::MissingCapacityPrerequisite` and its bounded
  prerequisite text at `rust/src/deployment.rs:371` are unchanged in shape;
  only the explanation now names the physical direct-pool sharing rule.
- No change was made to `ProviderClientPool`, transport dialing, proxy
  precedence, configuration validation, schema, or any other prerequisite.

## 4. Verification executed

### Commands run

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

### Results

All required checks passed on the final working tree:

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` — exit 0.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings` — exit 0.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1` — exit 0; 128 test-binary result lines, 2,080 passed, 0 failed, 2 ignored (the pre-existing `dashboard_ttft_qualification` manual 10k/100k run and the Ollama-dependent `embeddings_api` test).
- `uv run ruff format --check scripts/ tests/tooling/` — exit 0; 118 files already formatted.
- `uv run ruff check scripts/ tests/tooling/` — exit 0; all checks passed.
- `uv run pyright scripts/` — exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` — exit 0; 586 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py` — exit 0; `status: pass`, `docs_checked: 7`, version 0.8.3.
- `git diff --check` — exit 0; no whitespace errors.

Focused evidence from implementation:
- `cargo test --lib deployment` — 33 passed, 0 failed.
- `cargo test --test capacity_posture` — 13 passed, 0 failed.
- `cargo test --test deployment_profile` — 16 passed, 0 failed.

## 5. Invariant review

- Only an explicitly declared `public` posture runs the prerequisite:
  `resolve_capacity` returns before the check for `local` and inherited
  postures, pinned by `rust/src/deployment.rs:943` and
  `rust/src/deployment.rs:966`.
- The threshold remains 64 and remains a max over one provider, never a sum;
  `rust/src/deployment.rs:1082` pins the one-provider rule.
- Proxy precedence is not restated: `physical_pool_count` delegates to
  `resolve_account_proxy_url` (`rust/src/deployment.rs:508`).
- The error variant and structure are unchanged; diagnostics name only
  configuration keys and counts, with account names, proxy URLs, and
  environment values absent (`rust/src/deployment.rs:371`).
- `check-config` and startup share the same `Config::capacity` /
  `resolve_capacity` path; the two surfaces agree in
  `rust/tests/capacity_posture.rs:380` and `:423`.
- Disabled accounts are excluded by the filter at
  `rust/src/deployment.rs:507`, and unused clients for disabled accounts do
  not contribute.
- No transport, protocol, pool construction, config leaf, reload rule, or
  migration changed.

## 6. Failure and recovery review

An unresolved proxy reference contributes zero pools and therefore fails the
prerequisite rather than overstating fan-in; its own configuration error is
still reported by the owning pool construction and the capacity refusal does
not hide an earlier configuration error
(`rust/tests/capacity_posture.rs:447`). Arithmetic saturates on a
multiplication overflow instead of wrapping. The check is startup/validation
only and holds no connection, lock, or background state, so there is no
cancellation or partial-persistence path.

## 7. Migration and compatibility review

No schema migration, configuration leaf, reload classification, or protocol
change. The compatibility consequence is deliberate and documented in
`docs/deployment.md:213`: a configuration that explicitly declares
`deployment.capacity = "public"` while several unproxied accounts share a
pool below 64 `max_connections` is now refused at load time. Configurations
without an explicit declaration (`inherit`) and explicit `local`
configurations are unaffected. No grandfathering or fallback arithmetic was
added.

## 8. Security review

The helper is pure, reads configuration only, opens no outbound connection,
and performs no credential resolution beyond the existing proxy-reference
owner. Diagnostics are bounded configuration key/count text and never include
account names, proxy URLs, or environment variable values. No secret,
credential, request body, or identifier is logged or persisted.

## 9. Documentation and operations

- `docs/deployment.md:213` states the physical fan-in arithmetic, direct-pool
  sharing, proxy-split rule, threshold, validation-arithmetic nature, and the
  compatibility consequence.
- `rust/config.example.toml:16` describes the checked facts and keeps the
  template hash lock updated in `rust/assets/runtime-manifest.json`.
- `plans/subsystems/deployment-capacity-roadmap.md` and
  `plans/registry.md` record closure.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | No live throughput or representative-hardware measurement was run for this milestone. | The check is configuration validation arithmetic, not a serving-envelope measurement; no throughput claim is made. | None for this milestone; public-profile scale qualification remains `public-deployment` M008, separate and blocked on representative hardware. |

## 11. Roadmap disposition

Milestone closed; no next dependency is blocked by it. The physical counting
rule now matches the provider client pool topology, and the remaining
public-profile scale evidence question stays with `public-deployment` M008.

## 12. Registry updates

`plans/registry.md` Deployment capacity rows and the
`plans/subsystems/deployment-capacity-roadmap.md` milestone table mark M014
closed and point at this record. M012 is closed in the same table and points at
its own record; no closed milestone disposition or accepted ADR was changed.
The closed `deployment-capacity` M008 record received only a factual
line-citation correction for two test lines moved by this milestone.
