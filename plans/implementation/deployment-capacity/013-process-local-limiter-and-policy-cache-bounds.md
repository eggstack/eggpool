# Deployment Capacity Milestone 013 — Process-local per-principal bounds

Status: implemented

Repository baseline: `4571f26b` (branch `feat/routing-exposure-provider-family-correction`), schema head v86. The only working-tree change at baseline is the pre-existing dirty submodule `artifacts/eggpool-eggfetch-030`, which this milestone neither stages nor touches.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-13--process-local-per-principal-bounds`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — a configured bound is enforced truthfully on every process-local structure that claims to honour it.
- `plans/000-long-term-specification.md#5-performance-posture` — process-local state stays bounded; the single gate and runtime flavor are unchanged.
- `plans/001-terminology-and-domain-model.md` — principal, policy snapshot, rate bucket, and tracked-state vocabulary.

Applicable ADRs:

- None required. No schema, protocol, configuration leaf, reload classification, or decision record changes. The milestone uses the existing live-reloadable `[admission_fairness].max_tracked_principals` leaf (default 4,096, validated 1–65,536) as the one bound for the process-local per-principal tables it touches.

Primary class: infrastructure

## 1. Objective

Two process-local per-principal structures honour the same configured bound and evict by recency rather than by hash order: the model-policy snapshot cache keeps its most recently used snapshots up to `[admission_fairness].max_tracked_principals` with deterministic least-recently-used eviction, and the requested-tokens-per-second limiter caps its tracked principals at that configured value instead of a hard-coded 4,096. No principal's active token bucket is silently reset at a stale fixed cap, and no cache eviction is chosen by arbitrary map iteration order.

## 2. Why this milestone is ready

No hard dependency is open. `max_tracked_principals` already exists, is validated, is live-reloadable, and already bounds the fairness limiter and raw-body active keys. Both caches and their eviction sites are small, owned, and observable with focused tests. The policy service is constructed from the generation's configuration at `rust/src/coordinator/endpoints.rs:1963`, and the token-rate limiter is process-owned in `AppState`; no new configuration leaf or storage change is required.

Stable interfaces and owners:

- Policy snapshot cache: `rust/src/model_policy.rs` (`POLICY_CACHE_CAPACITY`, `ModelPolicyService`, `cached_snapshot`, `rebuild`, cache insertion).
- Generation service construction: `rust/src/coordinator/endpoints.rs:1963`.
- Token-rate limiter: `rust/src/request/token_rate.rs` (`MAX_TRACKED_PRINCIPALS`, `TokenRateLimiter::admit_at`, state eviction).
- Token-rate call path: `rust/src/server/middleware.rs:702`, `rust/src/coordinator/endpoints.rs` (`AdmissionContext`), `rust/src/coordinator/publication.rs:1097-1110`, `rust/src/user_budget.rs::admit_token_rate`.
- Configuration and reload classification: `rust/src/config.rs:1401-1415`, `:2770`, and `rust/src/config_reload_policy.rs:556-566`.

## 3. Current implementation evidence

- `PolicyCacheCapacity` is a private constant of 256 (`rust/src/model_policy.rs:15`). The cache is `Arc<Mutex<HashMap<String, Arc<ModelPolicySnapshot>>>>` (`:258`), created empty at `:326-330`. `cached_snapshot` (`:344-353`) reads by key and checks the revision but does not record recency.
- On insert, when the cache is full and the key is new, the service evicts `cache.keys().next().cloned()` (`rust/src/model_policy.rs:1189-1197`) — an arbitrary entry in hash-map iteration order. Under more than 256 active members, a miss can evict a hot member immediately, forcing its next request through `rebuild` and its additional gate acquisition. The cache is bounded but its replacement policy is not recency-based.
- `[admission_fairness].max_tracked_principals` is a `usize` defaulting to 4,096 (`rust/src/config.rs:1404`, `:1412`), validated to 1–65,536 (`:2770-2773`), classified `Live` for reload (`rust/src/config_reload_policy.rs:560`), and passed to the fairness limiter (`rust/src/request/admission_fairness.rs:23`, `:67`, `:171`) and the raw-body budget policy (`rust/src/server/middleware.rs:699-703`).
- The token-rate limiter uses a private constant `MAX_TRACKED_PRINCIPALS: usize = 4096` (`rust/src/request/token_rate.rs:16`), independent of configuration. When a new principal needs a bucket and the table is at capacity, it evicts the least recently seen stale entry if one exists, otherwise the least recently seen entry (`:94-112`). With `max_tracked_principals` configured above 4,096, the fairness limiter admits up to the configured count, while the token-rate limiter silently evicts tracked principals at 4,096 and resets their consumed token budget.
- The token limiter is constructed by `TokenRateLimiter::default()` in the serving path (`rust/src/server/mod.rs:528`); the fairness limiter and token limiter are per-process and survive generation reloads. `admit_token_rate` (`rust/src/user_budget.rs:1620-1633`) passes only the per-member ceiling, principal id, proof, and clock into `admit_at`; no bound is available there today.
- `ModelPolicyService` is constructed for each generation by `rust/src/coordinator/endpoints.rs:1963` with the database only; the generation builder has the resolved configuration in scope.

## 4. Invariants that must not regress

- `cached_snapshot` still returns a snapshot only when its stored revision equals the revision just probed; a poisoned cache mutex still answers `None` and falls back to rebuild rather than panicking or serving stale policy.
- No policy snapshot, rate decision, or limiter state is shared between processes; both structures stay process-local and ephemeral across restart.
- The single SQLite gate, connection, and runtime flavor are untouched.
- The fairness limiter's refusal vocabulary, windows, stale threshold, and token refill arithmetic are unchanged; `admit_at` remains the sole decision owner.
- A configured `max_tracked_principals` continues to bound the fairness limiter and raw-body keys exactly as before; the milestone adds no second interpretation of the leaf.
- Eviction never removes the entry being accessed or inserted; deterministic recency ordering never depends on `HashMap` iteration order.
- Memory remains bounded by the configured principal count; no preallocation proportional to 65,536 snapshots or buckets is added.

## 5. Scope

### In scope

- Replacing the arbitrary eviction in the policy snapshot cache with deterministic LRU and sizing it from the resolved `admission_fairness.max_tracked_principals`.
- Passing the same resolved bound through the admission and publication context into the token-rate limiter so its tracked-principal cap follows configuration, including a live reload.
- Promoting cache entries on a valid hit and on insertion; keeping the stale-revision behavior and rebuild fallback intact.
- Focused tests for both bounds, live reload, recency order, and token-bucket preservation; documentation of the shared bound.

### Explicitly out of scope

- Any new configuration leaf, validation range, or reload classification.
- Sharing these tables between processes, persisting them, or moving them into SQLite.
- Changing any rate window, stale threshold, refill formula, refusal scope, or retry value.
- Changing the fairness limiter's refusal behavior when its table is full with no stale entry (it still refuses with `principal_state_capacity`).
- Changing model-policy snapshot contents, revision semantics, or rebuild SQL.
- Changing raw-body budget policy beyond continuing to receive the same bound.

## 6. Required production changes

**Policy cache LRU.** Replace the cache's map-only structure with a bounded LRU that records recency deterministically (for example a map from key to entry plus an ordering structure, or a monotonically increasing access counter stored with each entry; no external dependency is required). Capacity comes from the resolved `admission_fairness.max_tracked_principals` for the serving generation; construct the generation's `ModelPolicyService` with that value (e.g. a `with_cache_capacity` constructor) and keep the existing `new` default for CLI/admin/test services that do not serve long-lived request caches. Clamp capacity to at least 1. `cached_snapshot` promotes the entry when the revision matches; a revision mismatch returns `None` and leaves the rebuild path to replace/promote the entry. Insertion promotes the new snapshot and, when at capacity for a new key, evicts the least recently used entry deterministically. Keep the poisoned-mutex fallback. Because `max_tracked_principals` is `Live`, verify how a reload rebuilds or reconfigures the generation; the bound that applies to requests after a successful reload must be the reloaded value, not only the startup value.

**Token-rate limiter bound.** Remove the fixed `MAX_TRACKED_PRINCIPALS` as the decision bound. Obtain the resolved `max_tracked_principals` from the same active admission fairness configuration that already feeds the fairness limiter and raw-body policy (`middleware.rs:694-703`), carry it through `AdmissionContext` and the publication input to `user_budget::admit_token_rate`, and pass it to `TokenRateLimiter::admit_at`. Alternatively, if the limiter is reconfigured on reload, prove the same per-request outcome; either way one configured value governs. The eviction rule stays stale-first then least-recently-seen, but the threshold is the live bound rather than 4,096. When the table is at the bound and no stale entry exists, keep today's least-recently-seen eviction behavior rather than inventing a refusal path, and ensure the new bound is used for both the capacity check and the test-visible bound. No new refusal vocabulary is introduced.

**Rust documentation and comments.** Update the constants' documentation and the operator documentation for `[admission_fairness].max_tracked_principals` (including `rust/config.example.toml` if it describes the leaf) to state that the value bounds the fairness limiter, raw-body active keys, policy snapshot cache, and requested-token buckets, and that a reload applies to subsequent requests. Do not add a second configuration key.

## 7. Ordered work packages

### Work package A — LRU policy snapshot cache

Intent: stop arbitrary eviction from discarding hot member policies.

Required changes:

- Implement the bounded LRU and capacity injection; wire the generation builder to pass resolved `max_tracked_principals`.
- Keep revision matching, poisoned-cache fallback, and rebuild behavior unchanged.

Acceptance evidence:

- A unit test with capacity 2 inserts A and B, reads A (hit), inserts C, and asserts B is evicted and A survives; repeat with capacity 1 and with a revision change to prove mismatch is never served.
- A test proves the serving generation's cache capacity equals the configured value and that a live reload with a new value uses the new capacity for subsequent requests.
- No test relies on `HashMap` order; repeated runs are deterministic.

### Work package B — Configured token-rate tracked-principal bound

Intent: make the documented tracked-principal ceiling actually bound token buckets.

Required changes:

- Plumb resolved `max_tracked_principals` from the active fairness configuration to `admit_token_rate`/`TokenRateLimiter::admit_at`; remove reliance on the fixed 4,096 constant.
- Keep stale-first then LRU eviction and the existing decision vocabulary; update call sites and test helpers.

Acceptance evidence:

- With a configured bound of 2 (or another small validated value), the limiter tracks at most 2 principals, evicts a stale entry first, and then evicts least-recently-seen; with a bound above 4,096 (test with a small runtime substitute or direct limiter bound if inserting 4,097 entries is slow, or explicitly test 4,097 if acceptable) no eviction occurs at 4,096.
- A live reload raising or lowering the bound changes the effective cap for subsequent admissions without restart.
- A principal's bucket tokens are preserved while it remains within the bound, so it does not receive a fresh full bucket after unrelated principals arrive.

### Work package C — Equivalence and guard coverage

Intent: prove no behavioral decision moved.

Required changes:

- Re-run the fairness limiter and admission fairness tests with configured bounds; ensure refusal scopes and retry values are unchanged.
- Add or extend a guard only where a stable structural invariant exists (for example that the policy cache capacity is derived from `max_tracked_principals` and no hard-coded token-rate cap remains referenced in the decision path). Do not add brittle line-number guards.
- Confirm the existing reload classification test still sees `admission_fairness.max_tracked_principals` as `Live`.

Acceptance evidence: focused tests, existing tooling guards, and both Cargo profiles pass.

## 8. Failure, cancellation, restart, contention semantics

Both structures remain in-process mutex-protected state with short critical sections; a poisoned mutex preserves today's behavior (policy cache returns `None`; token limiter lock helper behavior unchanged). A cache miss or eviction only costs a rebuild on a future request and never changes a decision; the revision probe still gates snapshot freshness. Cancellation during a rebuild leaves no cache corruption. Process restart clears both structures; the configured bound is re-read from configuration. On reload, no request may observe a partially updated bound: the generation's resolved configuration governs the request's fairness and token decisions, and the policy cache bound either moves with the rebuilt generation or is updated atomically under the cache mutex; tests must prove old bound values do not leak into post-reload requests. Concurrent access serializes on each structure's mutex, never on the SQLite gate for the limiter decisions.

## 9. Compatibility and migration

No schema migration, config leaf, wire change, response header, or refusal change. Two configuration-dependent effects are intentional and documented: (1) the default serving generation now sizes the policy cache to the configured default 4,096 (up from the private 256) with LRU retention, so memory grows only as active members use distinct snapshots and is bounded by the existing validated maximum; (2) an operator who raises `max_tracked_principals` above 4,096 now gets token buckets tracked up to that value instead of silently losing them at 4,096, and an operator who lowers it below 4,096 gets the token limiter bounded to the same lower value. Existing default behavior for requests with up to 4,096 tracked principals is unchanged except that policy snapshots are retained in recency order rather than arbitrary order. CLI/admin `ModelPolicyService` instances that do not cache request snapshots keep their lightweight default.

## 10. Required tests

- Policy cache LRU capacity/eviction/promotion, revision mismatch, poisoned fallback, and configuration wiring including reload.
- Token-rate bound: configured small bound, bound above the old constant, stale-first then LRU eviction, bucket preservation, live reload, and unchanged decisions/retry values.
- Fairness and raw-body bound tests unchanged; configuration validation tests unchanged; reload classification guard passes.
- Existing admission-facts tests still pass with the configured policy cache capacity.
- Serial execution with `--test-threads=1`; no sleeps.

Focused targets (choose matching existing binaries; do not invent target names):

```bash
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets model_policy -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets token_rate -- --test-threads=1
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

- Operator documentation for `admission_fairness.max_tracked_principals` (deployment/config guide and `rust/config.example.toml` comment if present) names the four process-local structures it bounds and the live-reload behavior.
- The architecture deep-dive that describes the policy cache or rate limiters is updated if it states the old 256/4,096 constants.
- Roadmap `deployment-capacity` M013 body links this plan; closure record updates the status table.

## 13. Acceptance criteria

- The policy snapshot cache evicts deterministically by recency, never by hash iteration order, and its capacity follows the serving generation's configured `admission_fairness.max_tracked_principals`.
- The token-rate limiter's tracked-principal bound equals the same configured value at every request, including after a live reload; no separate 4,096 ceiling remains in the decision path.
- A principal's token bucket is not evicted while it remains within the configured bound; decisions and headers for all existing admission cases are unchanged.
- Cache hits still require a matching policy revision and a poisoned cache still falls back to rebuild.
- Both Cargo profiles, the full serial Rust suite, and the tooling suite pass; closure evidence lists what was not verified.

## 14. Stop conditions

Stop and report rather than improvise if: honoring the bound requires a new configuration leaf or changes reload classification; memory growth cannot be bounded without changing the snapshot representation or adding an eviction policy not described here; the token limiter would need a new refusal scope or header to satisfy the bound; the generation reload path cannot deliver a consistent bound to post-reload requests; or any existing fairness, budget, or policy decision changes outside the documented configuration effect.

## 15. Closure evidence required

- Diff summary naming the LRU structure, capacity wiring, token-rate bound plumbing, and removed constant.
- Test results for LRU determinism, revision safety, configured capacity, live reload, token eviction order, and bucket preservation.
- Full serial Rust suite result with exit code, both Clippy profiles, fmt, and tooling suite result.
- Documentation diff list and confirmation that `max_tracked_principals` remains the only configuration owner for these bounds.
- Explicit list of commands not run and anything unverified (for example a large-cardinality load run beyond the unit fixture).

## 16. Handoff notes

- Use one source of truth for the bound: pass the resolved value from the active generation/configuration; do not cache an old value on a long-lived service without a reload hook.
- Keep the cache's poisoned-mutex fallback; replacing the `Mutex` with a non-poisoning primitive is out of scope and could change failure behavior.
- The token limiter lives in `AppState` and survives reload; if you choose to store a bound rather than pass it per call, update it atomically on reload and test the old/new boundary.
- Run Rust tests serially; never stage or touch `artifacts/eggpool-eggfetch-030`.
