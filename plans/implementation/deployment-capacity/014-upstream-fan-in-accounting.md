# Deployment Capacity Milestone 014 — Upstream physical fan-in accounting

Status: implemented

Repository baseline: `595db2e4` (branch `feat/routing-exposure-provider-family-correction`), schema head v86. The only working-tree change at baseline is the pre-existing dirty submodule `artifacts/eggpool-eggfetch-030`, which this milestone neither stages nor touches.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-14--upstream-physical-fan-in-accounting`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — a declared capacity claim is truthful and fail-closed; an optional declaration is inert unless selected.
- `plans/000-long-term-specification.md#5-performance-posture` — the provider transport and its HTTP/1.1 physical connection policy stay as they are; this milestone measures them, it does not change them.
- `plans/001-terminology-and-domain-model.md` — provider, account, pool, and fan-in vocabulary.

Applicable ADRs:

- None required. The transport shape, HTTP/1.1-only upstream policy, pool implementation, and threshold are unchanged. If review finds that honoring the physical count requires a transport change or a new pool sharing rule, stop: that crosses the provider-transport boundary and the evidence gate.

Primary class: infrastructure

## 1. Objective

The declared-`public` capacity prerequisite counts the physical upstream pools the provider transport actually builds: a provider's direct accounts share one `max_connections` pool, and only an enabled account whose proxy resolves gets a separate `max_connections` pool of its own. An instance that declares `[deployment].capacity = "public"` is accepted only when one provider's physical fan-in reaches the existing 64-connection threshold, and refused with the existing prerequisite error naming the configuration key when it does not. Nothing changes for `local` or inherited postures, and no transport, pool, protocol, or threshold changes.

## 2. Why this milestone is ready

No hard dependency is open. The capacity prerequisite check exists and is already limited to an explicitly declared public posture. The provider transport exposes its physical connection policy, and the client pool's construction rule is a small, pure function of provider, accounts, and proxy resolution. No ADR, schema, migration, or configuration leaf is needed. The change is a correction to an existing check, exercised by the existing deployment unit tests and the capacity-posture CLI integration target.

Stable interfaces and owners:

- Capacity prerequisite check and constant: `rust/src/deployment.rs` (`PUBLIC_MIN_UPSTREAM_FAN_IN`, `CAPACITY_FAN_IN_PREREQUISITE`, `check_capacity_prerequisites`, `resolve_capacity`).
- Proxy resolution rule: `Config::resolve_account_proxy_url` in `rust/src/config.rs:2627-2659`.
- Physical pool construction: `rust/src/providers/client_pool.rs` (`ProviderClientPool::from_config`, `get_client`).
- Physical connection ceiling: `rust/src/providers/transport.rs` (`build_eggfetch_client`, `PhysicalConnectionPolicy { max_live: Some(config.max_connections) }` at `:968-976`).
- Existing tests: `rust/src/deployment.rs` unit tests and `rust/tests/capacity_posture.rs`.
- Operator configuration example and deployment guide where the prerequisite is documented.

## 3. Current implementation evidence

- `PUBLIC_MIN_UPSTREAM_FAN_IN` is 64 (`rust/src/deployment.rs:269`), and the prerequisite text reads `providers.<id>.max_connections (at least 64 enabled-account connections required)` (`:371-372`).
- `check_capacity_prerequisites` (`rust/src/deployment.rs:484-502`) counts each provider's enabled accounts and multiplies that count by the provider's `max_connections`, then takes the largest provider result. It does not model how many physical pools the transport builds.
- The provider transport builds one Eggfetch client per `ProviderHttpClient`, HTTP/1.1 only, with `PhysicalConnectionPolicy { max_live: Some(config.max_connections), admission_timeout: Some(config.pool_timeout) }` (`rust/src/providers/transport.rs:940-980`). `max_connections` is the live physical connection ceiling per client, including idle pooled sockets.
- `ProviderClientPool::from_config` (`rust/src/providers/client_pool.rs:129-158`) builds exactly one direct client per provider and inserts it once (`:140-147`). For each account it resolves `config.resolve_account_proxy_url(account)` (`:150-155`); only when that returns a proxy URL does it build and insert a separate account client. `get_client` (`:162-185`) returns the account client when present, otherwise the shared direct client.
- Therefore, for a provider with `E` enabled accounts of which `P` resolve a proxy, the physical pools that can serve enabled accounts are `P` proxied account pools plus one shared direct pool if any enabled account resolves no proxy (that is, `E - P > 0` and resolution succeeded). Each pool is bounded by `provider.max_connections`. The current arithmetic `E * max_connections` overstates a direct-account deployment by a factor of up to `E`.
- The capacity test fixture `capacity_ready_config(2)` (`rust/src/deployment.rs:574-600`) passes with two direct accounts at `max_connections: 32`, which is exactly the overcount: two direct accounts share one 32-connection pool. The test at `:916-945` asserts two accounts satisfy the prerequisite.
- `deployment.capacity` is restart-required; `local` and inherited postures never call the check (`rust/src/deployment.rs:474-478`).

## 4. Invariants that must not regress

- Only an explicitly declared `public` posture is checked; `local` and `inherit` behavior is byte-for-byte unchanged, and no existing instance is affected because it carries no explicit declaration.
- The threshold remains 64 and the one-provider semantics remain: the check takes the largest single provider's physical fan-in, not a sum across providers.
- The check's arithmetic must match `ProviderClientPool::from_config` and the transport's `max_live` policy; the resolution rule for an account's proxy has one owner (`resolve_account_proxy_url`), and this milestone does not restate a different precedence rule.
- The error variant and structure stay `DeploymentProfileError::MissingCapacityPrerequisite { posture, prerequisite }`; diagnostics remain secret-free and bounded, naming configuration keys and counts only — never account names, proxy URLs, or environment values.
- `check-config` and startup resolve the same posture through the same owner and agree on acceptance or refusal.
- Disabled accounts are not counted; unused clients built for disabled accounts do not contribute usable fan-in.
- No transport, protocol, pool construction, or connection-sharing behavior changes; the pool still builds one direct client and per-proxied-account clients exactly as today.

## 5. Scope

### In scope

- One physical-fan-in counting rule used by `check_capacity_prerequisites`: per provider, count proxied enabled accounts plus one shared direct pool when at least one enabled account uses the direct path; multiply the pool count by `max_connections`.
- Consistent use of `Config::resolve_account_proxy_url` for the per-account resolution, with an unresolved proxy reference contributing no proven pool (fail-closed) and never being counted as an extra direct pool.
- Updating the prerequisite wording, unit tests, capacity-posture CLI tests, and operator documentation to state the physical rule and its compatibility consequence.
- A parity test or assertion showing the count matches the topology `ProviderClientPool::from_config` builds for representative configurations.

### Explicitly out of scope

- Changing `PUBLIC_MIN_UPSTREAM_FAN_IN`, `pool_timeout_s`, `max_connections` validation bounds, or any provider transport setting.
- Changing the transport to HTTP/2, multiplexing, connection sharing across proxied accounts, or account pool redesign.
- Changing `local` or inherited postures, or adding a grandfather flag, warning-only mode, or new configuration leaf.
- Any throughput or capacity guarantee; the prerequisite remains a structural minimum, not a measured serving envelope.
- Any schema, migration, API, or wire change.

## 6. Required production changes

**Physical fan-in owner.** Add or extract a pure counting function in `rust/src/deployment.rs` that takes `&Config` and returns the largest provider physical connection count without touching the network. For each provider:

1. Count only enabled accounts.
2. For each enabled account, call `config.resolve_account_proxy_url(account)` — the same function `ProviderClientPool::from_config` calls.
3. `Ok(Some(_))` contributes one proxied pool; `Ok(None)` marks the shared direct pool as needed; `Err(_)` contributes no proven pool (fail-closed; the underlying configuration error remains owned by its existing validation/pool path).
4. Pools = proxied pool count + (1 if a direct pool is needed else 0); connections = pools × `provider.max_connections` using saturating arithmetic.
5. Take the maximum over providers; if no provider has an enabled, resolved pool, the count is 0 and the existing missing-prerequisite refusal applies.

Call `resolve_account_proxy_url` once per enabled account in this helper; do not duplicate its precedence (inline `proxy_url`, then `proxy_url_env`, then named `proxies` entry). Treat a resolution error as zero pools so a broken proxy reference can never satisfy the public prerequisite by arithmetic. If `check-config` surfaces this capacity refusal before the configuration error that explains the unresolved proxy, the milestone must not hide that configuration error: record the observed `check-config` ordering in the closure evidence and surface the config error through its existing owner if needed without adding a new error variant unless the stop condition applies.

**Wiring and wording.** Use the helper in `check_capacity_prerequisites` for the existing comparison. Update `CAPACITY_FAN_IN_PREREQUISITE` wording to describe physical upstream connections and the two ways to increase them (raising `providers.<id>.max_connections` within its validation range, or giving accounts their own proxied pools), without naming any account, URL, or environment variable. The error variant stays unchanged.

**Documents.** Update the deployment guide and any template comment that states the fan-in prerequisite to match the physical rule. If `architecture/` describes the prerequisite as an enabled-account multiplication, correct that sentence to the physical count.

## 7. Ordered work packages

### Work package A — Physical counting rule and parity with the pool

Intent: replace the overcounting arithmetic with one rule that mirrors the transport topology.

Required changes:

- Implement the pure counting helper and wire it into `check_capacity_prerequisites`.
- Ensure the helper is the only place that computes this count for the check; the client pool stays the owner of client construction.

Acceptance evidence:

- Unit tests cover: one provider with two direct enabled accounts at `max_connections: 32` → 32 (refused); one provider with one direct enabled account at `max_connections: 64` → 64 (accepted); two proxied enabled accounts at 32 → 64 (accepted); one direct plus one proxied at 32 → 64 (accepted); proxied accounts mixed with disabled accounts → disabled excluded; zero enabled accounts → 0; an account whose proxy env is unresolved → contributes zero and cannot satisfy the threshold.
- A parity test builds `ProviderClientPool::from_config` for at least the direct-only, proxied-only, and mixed cases and compares the number of distinct clients/pools the pool exposes (using an existing accessor or a test-only helper; do not add production diagnostics for this) with the helper's pool count.

### Work package B — Update prerequisite fixtures, wording, and diagnostics

Intent: make the check and its refusal message truthful and keep startup and `check-config` identical.

Required changes:

- Update `capacity_ready_config` and the existing deployment tests so the passing baseline fixture uses one physical pool of 64 (or proxied accounts) rather than two direct accounts at 32; add the explicit refusal case for the old fixture as a regression pinning the corrected behavior.
- Update `CAPACITY_FAN_IN_PREREQUISITE` text and any tests asserting the message; keep it secret-free and bounded.
- Update the `rust/tests/capacity_posture.rs` expectations and add a case where `eggpool check-config` and the serve-time resolution agree on a direct-only shortfall and a proxied success.

Acceptance evidence: the focused deployment tests and capacity-posture target pass; error structure and privacy assertions hold.

### Work package C — Operator documentation and compatibility record

Intent: state the intentional refusal of arithmetically passing but physically short declared-public instances.

Required changes:

- Update the deployment guide/template where the prerequisite is documented; describe the direct-pool sharing rule and the remediation paths (raise `max_connections` within its bounds, configure per-account proxies, or stop declaring `public`).
- Record the compatibility consequence in this plan's closure and roadmap: an existing instance with an explicit `[deployment].capacity = "public"` and several unproxied accounts that passed `enabled_accounts × max_connections ≥ 64` while its actual direct pool is below 64 will now refuse to start at the next restart with the existing missing-prerequisite error. This is intentional: the declaration was factually wrong. No automatic migration or grandfathering is added.

Acceptance evidence: docs diff names the rule; a regression test pins the refusal; closure states the affected configuration shape explicitly.

## 8. Failure, cancellation, restart, contention semantics

`resolve_capacity` is a pure startup/config-check operation; it has no runtime contention, cancellation, or restart state. A proxy-resolution error yields zero proven pools for that account so the check fails closed; the operator must repair the proxy reference before the account can contribute fan-in. Because `deployment.capacity` is restart-required, an existing serving process keeps its current posture until a restart or reload classification says otherwise, and no live request path is affected. Concurrent `check-config` invocations only read the config and environment and are stateless. The pool constructor remains all-or-nothing and is unchanged; if it fails on a proxy error, that existing error is reported by its owner.

## 9. Compatibility and migration

Intentional compatibility change for explicit public declarations: arithmetic based on enabled accounts is replaced by physical pool accounting. Instances that previously passed the prerequisite solely because multiple unproxied accounts multiplied one shared pool now refuse with `MissingCapacityPrerequisite` naming `providers.<id>.max_connections`. The error is the same variant and shape, so existing error handling and non-secret diagnostics keep working; only the wording is clarified. `local` and inherited postures are unchanged and never checked. No configuration leaf is added or renamed; `providers.<id>.max_connections` validation bounds remain 1–1,024 and the public threshold remains 64. No database migration, wire change, or provider transport change exists. There is no automatic grandfather path: an operator either raises the pool size, configures per-account proxies so those accounts get separate pools, or stops declaring `public`.

## 10. Required tests

- Unit tests in `rust/src/deployment.rs` for all Work package A cases plus error-variant and secret-free diagnostic assertions.
- Parity test against `ProviderClientPool::from_config` for direct-only, proxied-only, mixed, and disabled-account configurations.
- `rust/tests/capacity_posture.rs` focused integration for `check-config` and startup refusal/acceptance with the corrected rule.
- Regression test pinning the old two-direct-accounts-at-32 fixture as refused; tests for one direct pool at 64 and two proxied pools at 32 accepted.
- Existing deployment-profile eligibility tests pass unchanged for `local` and `inherit`.
- Serial execution with `--test-threads=1`.

Focused targets:

```bash
cargo test --manifest-path rust/Cargo.toml --lib deployment -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
```

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- Deployment guide and `rust/config.example.toml` comments where the public fan-in prerequisite is stated: describe the physical direct-pool sharing and proxy-split rule, threshold unchanged, and the compatibility consequence for explicit declarations.
- `architecture/` sentence describing the prerequisite if it uses enabled-account multiplication.
- Roadmap `deployment-capacity` M014 body links this plan; closure record updates the status table and records the compatibility consequence.

## 13. Acceptance criteria

- The declared-public prerequisite computes one physical pool per provider for direct enabled accounts (shared), plus one pool per enabled account whose proxy resolves; disabled accounts and unresolved proxies contribute no proven pool.
- A provider with two direct accounts at `max_connections: 32` is refused; the same provider with `max_connections: 64`, or with two proxied accounts at 32, or one direct plus one proxied at 32, is accepted.
- The error variant and threshold are unchanged; diagnostics name only configuration keys and counts; `check-config` and startup agree.
- `local` and inherited postures are unchanged; no transport, pool, protocol, config leaf, schema, or migration change exists.
- Both Cargo profiles, the full serial Rust suite, the focused CLI test, and the tooling suite pass; closure evidence lists what was not verified (including no live throughput measurement).

## 14. Stop conditions

Stop and report rather than improvise if: the physical topology cannot be counted reliably without exposing a new production API or changing `ProviderClientPool`; resolving a proxy requires changing the precedence rule or moving environment resolution to another owner; the refusal must be softened to a warning or grandfathered to avoid breaking an existing deployment (return that compatibility decision to the operator rather than adding a silent bypass); the prerequisite wording cannot stay secret-free; or a transport or pool mental model differs from the code at implementation time (verify against `ProviderClientPool::from_config` and `PhysicalConnectionPolicy` before editing).

## 15. Closure evidence required

- Diff summary naming the counting helper, its call site, the client-pool parity test, and updated fixtures/wording.
- Test results for every configuration shape in section 13 plus error-variant/privacy assertions and the focused `capacity_posture` target.
- Full serial Rust suite result with real exit code, both Clippy profiles, fmt, and tooling suite result.
- Documentation diff list; explicit compatibility statement naming the configuration shape that now refuses.
- Explicit list of commands not run and anything unverified (for example no representative-hardware throughput claim; that remains under `public-deployment` M008).

## 16. Handoff notes

- Read `ProviderClientPool::from_config` and `ProviderHttpConfig::try_from` before implementing; the count must mirror the code, not the prerequisite's old wording.
- Call `resolve_account_proxy_url` rather than reimplementing proxy precedence, and remember it reads environment variables via `proxy_url_env`; a test that mutates environment variables must serialize and restore them.
- Keep the counting helper pure and synchronous; this check runs at startup and in `check-config`, not on request.
- Do not add a production accessor just for the parity test if a module-private test helper or existing count suffices.
- Run Rust tests serially; never stage or touch `artifacts/eggpool-eggfetch-030`.
