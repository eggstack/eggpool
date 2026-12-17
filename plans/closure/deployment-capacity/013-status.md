# Deployment Capacity Milestone 013 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/013-process-local-limiter-and-policy-cache-bounds.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-13--process-local-per-principal-bounds`

Repository baseline reviewed: `4571f26b` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- None yet — the implementation and this record are uncommitted working-tree
  changes on top of `4571f26b`. The commit that carries them also carries the
  roadmap and registry rows.

## 1. Executive finding

Both process-local per-principal structures are bounded by the configured
`admission_fairness.max_tracked_principals` value instead of a separate
implicit ceiling. The member-policy snapshot cache is a deterministic LRU with
sequence-number recency and deterministic tie-breaking, sized from the serving
generation's configured bound; the requested-tokens-per-second limiter follows
the same bound per request through a clone that shares its bucket state and
carries the bound, with stale-first then LRU eviction and no fixed 4,096
decision ceiling. `max_tracked_principals` remains the single configuration
owner; `admission_fairness` stays live-reloadable, and a reloaded generation's
bound applies to subsequent requests.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Deterministic LRU policy cache | `rust/src/model_policy.rs:24`, `rust/src/model_policy.rs:31`, `rust/src/model_policy.rs:97` | pass | Sequence-based recency plus deterministic rebase/tie-breaking; eviction never depends on `HashMap` iteration order. |
| Cache capacity follows configured `max_tracked_principals` | `rust/src/model_policy.rs:432`, `rust/src/model_policy.rs:436`, `rust/src/coordinator/endpoints.rs:1963` | pass | Generation construction uses `ModelPolicyService::for_generation`; the fixed 256 constant remains only the default constructor capacity. |
| Cache hit still requires matching revision; poisoned mutex falls back | `rust/src/model_policy.rs:459`, `rust/src/model_policy.rs:1438`, `rust/src/model_policy.rs:1468` | pass | Capacity-one and revision-mismatch test plus poisoned-cache test pin both invariants. |
| Live reload applies the new bound | `rust/src/model_policy.rs:1451`, `rust/src/config_reload_policy.rs:1214` | pass | Reload test proves the serving generation uses its configured capacity; reload classification confirms `admission_fairness.max_tracked_principals` is live. |
| Token-rate limiter carries one shared state plus bound | `rust/src/request/token_rate.rs:24`, `rust/src/request/token_rate.rs:93`, `rust/src/request/token_rate.rs:100` | pass | Clone shares the `Arc` state and carries `max_tracked_principals`; `with_max_tracked_principals` clamps to at least one. |
| Bound wired from the active generation on every request | `rust/src/server/middleware.rs:944`, `rust/src/user_budget.rs:1636` | pass | Admission middleware attaches the active generation's fairness bound to the limiter clone; `admit_token_rate` passes the limiter's bound into `admit_at`. |
| Stale-first then LRU eviction, bucket preservation, removed 4,096 ceiling | `rust/src/request/token_rate.rs:107`, `rust/src/request/token_rate.rs:161`, `rust/src/request/token_rate.rs:253`, `rust/src/request/token_rate.rs:357` | pass | Tests cover small bound, stale-first order, LRU retention under a small bound, live bound change, and a configured bound above the former 4,096 fixed ceiling. |
| `max_tracked_principals` sole configuration owner | `rust/src/config.rs:1407`, `rust/src/config.rs:2773` | pass | No new configuration leaf; existing validation range 1–65,536 unchanged; policy cache and token limiter consume the same value. |
| Fairness/raw-body semantics and decisions unchanged | `rust/src/request/admission_fairness.rs:153`, Section 5 | pass | Fairness limiter arithmetic, refusal vocabulary, and raw-body bound tests pass unchanged. |
| Full verification matrix and docs | Section 4; Section 9 | pass | Matrix green; model-limits, deployment guide, and config template updated. |

## 3. Production implementation evidence

- `rust/src/model_policy.rs:24`: `PolicySnapshotCache` now tracks a
  monotonically increasing `last_access` sequence for each entry with
  deterministic tie-breaking and rebase at `rust/src/model_policy.rs:97`.
  `POLICY_CACHE_CAPACITY = 256` (`rust/src/model_policy.rs:17`) is only the
  default for non-generation constructors.
- `rust/src/model_policy.rs:432`: `ModelPolicyService::for_generation` sizes
  the cache from `config.admission_fairness.max_tracked_principals`;
  `with_cache_capacity` at `:436` clamps to at least one. The generation
  builder `rust/src/coordinator/endpoints.rs:1963` now calls
  `for_generation`.
- `rust/src/model_policy.rs:459`: cache hits still require the probed
  revision to match; a poisoned mutex still returns no cached snapshot and
  falls back to the owner's rebuild path.
- `rust/src/request/token_rate.rs:24`: `TokenRateLimiter` holds the shared
  `Arc` state plus `max_tracked_principals`; the clone method
  `with_max_tracked_principals` at `:93` bounds subsequent requests without
  copying buckets. `admit_at` at `:107` uses the passed bound and
  `eviction_candidate` at `:161` prefers fully stale buckets before the
  least-recently-used one. The former fixed 4,096 decision ceiling was
  removed.
- `rust/src/server/middleware.rs:944` attaches the active generation's
  bound to `state.token_rate` for the request; `rust/src/user_budget.rs:1636`
  passes `limiter.max_tracked_principals()` into the admission call so the
  decision and eviction bound cannot disagree.
- Tests live in `rust/src/model_policy.rs` (`:1419`, `:1438`, `:1451`,
  `:1468`), `rust/src/request/token_rate.rs` (`:253`, `:264`, `:284`,
  `:305`, `:357`), `rust/src/user_budget.rs:1962`, and
  `rust/src/config_reload_policy.rs:1214`.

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

Commands not run: a large-cardinality live load run beyond the unit/fixture
bounds. The bound and eviction behavior are proven by unit tests and the
configured-value reload test, not by a sustained multi-principal load test.

## 5. Invariant review

- `cached_snapshot` returns a snapshot only when its stored revision equals
  the revision just probed; the poisoned-mutex fallback answers no snapshot
  and rebuilds rather than panicking or serving stale policy
  (`rust/src/model_policy.rs:1438`, `rust/src/model_policy.rs:1468`).
- Both structures stay process-local and ephemeral across restart; no shared
  state between processes exists.
- The single SQLite gate, connection, and runtime flavor are untouched.
- Fairness limiter refusal vocabulary, windows, stale threshold, and token
  refill arithmetic are unchanged; `admit_at` remains the sole decision owner
  (`rust/src/request/admission_fairness.rs:153`).
- `max_tracked_principals` continues to bound the fairness limiter and raw-body
  keys exactly as before; this milestone adds no second interpretation of the
  leaf.
- Eviction never removes the entry being accessed or inserted; determinism
  does not rely on `HashMap` iteration order
  (`rust/src/model_policy.rs:97`, `rust/src/request/token_rate.rs:161`).
- Memory remains bounded by the configured principal count; no preallocation
  proportional to 65,536 snapshots or buckets was added.

## 6. Failure and recovery review

- Poisoned cache mutex: falls back to rebuild without panic or stale policy.
- Revision mismatch: leaves the rebuild path to the policy owner.
- Bound misconfiguration: existing validation rejects values outside 1–65,536
  before a generation is published; a reloaded bound only affects subsequent
  requests on the newly published generation.
- Eviction race: limiter state remains behind its existing short mutex
  critical section; stale-first then LRU selection happens in one locked
  decision, and a bucket being accessed is never evicted.
- Restart: both structures are in-memory only; no durable state or migration
  exists.

## 7. Migration and compatibility review

No schema migration, configuration leaf, reload rule change, wire change, or
public surface change. The existing `admission_fairness.max_tracked_principals`
configuration owner remains the only bound; its live-reload classification is
pinned by `rust/src/config_reload_policy.rs:1214`. A behavior change is that
the token-rate limiter now follows a configured bound above the former fixed
4,096 ceiling and evicts stale/LRU entries instead of using the old ceiling.

## 8. Security review

Both structures key per-principal policy or token-rate state in process memory
only, bounded by configuration; no credentials or policy bodies are persisted
or logged. Cache poisoned handling fails closed. Eviction never grants or
removes fairness state for an active bucket; a principal whose bucket is
evicted loses only its in-memory bucket and is treated as a fresh principal on
the next request, consistent with existing stale eviction. No secret enters
diagnostics.

## 9. Documentation and operations

- `docs/model-limits.md:175` names the four process-local structures bounded
  by `max_tracked_principals`, the LRU and stale-first eviction rules, and the
  live-reload behavior.
- `docs/deployment.md` documents the admission fairness bound semantics and
  reload behavior; `rust/config.example.toml:448` describes the four
  bounded structures and the 1–65,536 range.
- `plans/registry.md` and `plans/subsystems/deployment-capacity-roadmap.md`
  record closure.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | A large-cardinality live load run beyond the unit/fixture bound was not performed. | The LRU and bound plumbing are covered deterministically, but no sustained high-cardinality latency/memory curve was measured. | None for this milestone; profile against a real workload only if a future capacity decision needs it. |

## 11. Roadmap disposition

Milestone closed; no next dependency is blocked by it. The process-local policy
cache and token-rate limiter now share the single configured principal bound
and deterministic eviction semantics.

## 12. Registry updates

`plans/registry.md` Deployment capacity rows and the
`plans/subsystems/deployment-capacity-roadmap.md` milestone table mark M013
closed and point at this record. No closed milestone disposition or accepted
ADR was changed.
