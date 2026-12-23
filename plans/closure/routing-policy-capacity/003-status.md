# Routing Policy and Capacity Milestone M003 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/routing-policy-capacity/003-capacity-caps-and-overflow.md`

Source subsystem roadmap:

- `plans/subsystems/routing-policy-capacity-roadmap.md#12-milestone-status`

Repository baseline reviewed: `667ed4da56a253e0ec5c8ec3b0a5a647c7d042e0`

Implementation commits or pull requests:

- `019af6377a86a9c3e35019e226db52510bb5c3b9` — add routing concurrency caps, bounded queue, wait budget, and time-based overflow (M003), with the paired v90/v91 migration, process-owned registry, coordinator wait/reselect, operator surface, tests, and documentation.

## 1. Executive finding

Operators can cap concurrent upstream work at three granularities — one
provider, one provider/model pair, and one provider account — with a bounded
FIFO queue, a wait budget, and time-based overflow to another eligible
candidate. The capability is complete inside M003's stated boundary:

- durable per-key rows live in the additive v90 `capacity_policy` table with
  the paired PostgreSQL migration v91, target-specific constraints, and
  revision triggers that invalidate the existing policy snapshot;
- the immutable per-request snapshot resolves the applicable permit set in one
  canonical key order, and disabled, zero, or absent rows keep their documented
  semantics;
- a process-owned `CapacityRegistry` acquires every applicable key
  synchronously inside the existing selection lock, releases idempotently with
  the claim, queues a bounded waiter without a claim or lock, and promotes
  waiters in FIFO order under the admitted cap;
- both coordinator loops wait outside the lock up to the minimum applicable
  budget and re-enter the existing exclusion-and-reselect loop on expiry or
  overflow;
- the existing routing-policy page gains capacity create/edit/disable/revert
  with CSRF, admin gating, audit rows, and upstream facts;
- the status, runtime-diagnostics, and dashboard surfaces report per-key
  active counts, queued depth, maximum observed concurrency, bounded wait
  buckets, and overflow counts.

No cross-process or multi-node coordination and no adaptive capping exist; that
is the milestone's explicit boundary, not an incomplete part of it. One
implementation commit holds the code, tests, migrations, manifests, and
documentation; this record and the plan-status updates are a separate commit.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Durable capacity rows for provider, provider/model, and account keys with target-specific shape and bounds | `rust/assets/db/migrations/0090_capacity_policy.sql:8-42`; `rust/src/db/routing_policy.rs:58-185`; `rust/tests/routing_policy.rs:559`; `rust/tests/routing_policy.rs:727` | pass | Create, edit, disable, and revert are audited; invalid key shape, lengths, and ranges are refused before writing by the service and by SQLite CHECK constraints. |
| Paired PostgreSQL v91 migration and live schema parity | `rust/assets/db/postgres/091_capacity_policy.sql:5-56`; `rust/tests/postgres_migrations.rs:404`; `rust/tests/postgres_migrations.rs:696`; `rust/tests/schema_manifest_postgres.rs:327-339`; `uv run python scripts/generate_postgres_schema.py --check` | pass | Local PostgreSQL 17.12 disposable databases: migration target 7 passed including v87 through v91 upgrade and capacity object checks; schema manifest target 2 passed for parity and drift detection. |
| Revision triggers advance the routing-policy revision on insert, update, and delete; migration chain and manifest checks stay intact | `rust/assets/db/migrations/0090_capacity_policy.sql:46-56`; `rust/tests/routing_policy.rs:886`; `rust/tests/database_compatibility.rs:1189`; `rust/tests/schema_manifest.rs:26` | pass | Populated v77 upgrade reaches v90 and advances the revision through the capacity insert and delete; the SQLite chain ends at v90; the embedded manifest matches the live schema. |
| Snapshot resolves every applicable key in canonical order; specific keys intersect; disabled and zero caps contribute no permit; absent rows inherit | `rust/src/routing_policy.rs:30-48`; `rust/src/routing_policy.rs:189-226`; `rust/src/routing_policy.rs:586`; `rust/src/routing/capacity.rs:261-276`; `rust/tests/routing_policy.rs:559` | pass | The provider key and the provider/model key join when configured, every returned cap intersects, and the unique key prevents a same-kind duplicate; disabled, zero, and absent behavior is asserted. |
| Synchronous multi-key acquisition inside selection with no partial admission | `rust/src/routing/router.rs:554-574`; `rust/src/routing/router.rs:628-715`; `rust/src/routing/capacity.rs:88-160`; `rust/src/routing/capacity.rs:532`; `rust/src/routing/capacity.rs:578`; `rust/tests/routing_capacity.rs:411` | pass | A blocked key admits no other key; a refusal returns no claim and releases nothing. |
| Opposite key-input orders are deadlock free | `rust/src/routing/capacity.rs:88-160`; `rust/src/routing/capacity.rs:747`; `rust/src/routing/capacity.rs:532` | pass | Every acquisition sorts and deduplicates permits; a test acquires two overlapping key sets in opposite input orders and both complete under the cap. |
| Sustained concurrency never exceeds each configured key cap; provider, provider/model, and account caps act independently | `rust/tests/routing_capacity.rs:196`; `rust/tests/routing_capacity.rs:283`; `rust/tests/routing_capacity.rs:358`; `rust/tests/routing_policy_enforcement.rs:801-860` | pass | Loopback load with cap 2 and 16 concurrent requests observed upstream maximum 2, registry max observed 2, active 0, queued 0, and overflow 0 for each key kind; independent scope tests pass. |
| Bounded FIFO queue, wait budget, zero-budget and zero-depth overflow, and full-queue overflow | `rust/src/routing/capacity.rs:88-160`; `rust/src/routing/capacity.rs:611`; `rust/src/routing/capacity.rs:645`; `rust/src/routing/capacity.rs:724`; `rust/tests/routing_capacity.rs:454`; `rust/tests/routing_capacity.rs:508`; `rust/tests/routing_capacity.rs:601` | pass | Queue length is bounded per key; zero budget, zero depth, and a full queue overflow immediately; a queued waiter cannot block a later same-tier admission; timeout records the wait and overflow. |
| A queued request holds no claim and no selection lock; wait budget expiry excludes the candidate and reselects | `rust/src/routing/claim.rs:246-280`; `rust/src/routing/router.rs:600-626`; `rust/src/coordinator/finite.rs:820-831`; `rust/src/coordinator/streaming/coordinator.rs:277-290`; `rust/tests/routing_capacity.rs:601` | pass | `SelectionOutcome::Queued` carries no claim; coordinators await the wait outside the lock and re-enter the existing exclusion-and-reselect loop; overflow excludes the blocked account. |
| Overflow reselects a lower-priority tier without reordering eligible candidates | `rust/tests/routing_capacity.rs:454`; `rust/tests/routing_capacity.rs:508`; `rust/tests/routing_capacity.rs:601`; `rust/src/routing/router.rs:554-574` | pass | Capacity is an eligibility exclusion after the existing rank tiers; the tests observe the lower tier only after the higher tier's capacity is exhausted or blocked. |
| Claim release, cancellation, timeout, and drop release a permit exactly once and leave no waiter | `rust/src/routing/capacity.rs:372-410`; `rust/src/routing/capacity.rs:414-485`; `rust/src/routing/capacity.rs:683`; `rust/src/routing/claim.rs:313-400`; `rust/src/routing/claim.rs:440-460`; `rust/tests/routing_capacity.rs:675` | pass | Lease release uses an atomic release flag and drop; a cancelled or dropped grant releases the reserved permit; cancelled waiters remove themselves; rollback, release-active, and release-all paths release permits. |
| Process-owned registry is shared across generation handles and drains waiters under the admitted cap | `rust/src/runtime_lifecycle/process.rs:39`; `rust/src/runtime_lifecycle/process.rs:255-258`; `rust/src/runtime_lifecycle/generation.rs:772-790`; `rust/tests/routing_capacity.rs:755`; `rust/src/routing/capacity.rs:645` | pass | One registry lives on the process runtime and is cloned into both generation build paths; a waiter admitted after a generation swap drains under the cap. |
| Operator can create, edit, disable, and revert each key kind with CSRF, admin gating, audit, and upstream-fact display | `rust/src/server/dashboard/admin.rs:710-786`; `rust/src/server/mod.rs:1813-1817`; `rust/src/server/dashboard/render/routing_policy.rs:148-313`; `rust/src/server/dashboard/render/routing_policy.rs:542`; `rust/src/server/dashboard/render/routing_policy.rs:623`; `rust/tests/on_prem_admin_ui.rs:2111`; `rust/tests/routing_policy.rs:559` | pass | Both routes are registered and fence-checked; the page escapes identifiers and offers revert; the audit row records actor, target, and bounded detail; no audit is written on a refused or unchanged mutation. |
| Status, runtime diagnostics, and dashboard expose active, queued, max observed, wait buckets, and overflow per key | `rust/src/operations/status.rs:159-182`; `rust/src/runtime_lifecycle/diagnostics.rs:22-40`; `rust/src/server/health.rs:792-810`; `rust/src/server/dashboard/render/runtime.rs:223-272` | pass | The registry metrics feed the process diagnostics, the status snapshot, and the dashboard "Routing capacity" panel with an explicit empty state; see the low finding on direct rendering assertions. |
| Empty policy keeps baseline decisions; unreadable store fails closed; disabled pair still refused | `rust/tests/routing_capacity.rs:722`; `rust/tests/routing_policy_enforcement.rs:501`; `rust/tests/routing_capacity.rs:454`; `rust/tests/routing_policy.rs:559` | pass | No capacity rows return selection identical to baseline; an unreadable routing-policy store returns the typed unavailable result before selection on every surface; disabled and zero caps refuse without a claim. |
| No cross-process coordination, no adaptive capping, and no shared-permit production caller | `rust/src/runtime_lifecycle/process.rs:39`; `rust/src/routing/capacity.rs:77`; `rust/src/coordination/mod.rs:293`; `rust/src/coordination/mod.rs:740` | pass | The registry is process-owned; the older PostgreSQL shared-permit seam remains behind scoped dead-code allowances with no production caller; no cap-learning or cross-node behavior exists. |
| Loopback sustained-load cap observation and hot-path cost against baseline | `rust/tests/routing_policy_enforcement.rs:801-860`; `rust/tests/routing_policy_enforcement.rs:910-942`; local run output in section 4 | pass | Sustained-load observation and warm serial loopback timing recorded below; local debug loopback only. |
| No new configuration leaf, public protocol, wire codec, request shape, or selection score; docs and changelog updated | `architecture/deep-dive-routing.md`; `architecture/deep-dive-runtime.md`; `architecture/deep-dive-database.md`; `docs/deployment.md`; `CHANGELOG.md`; `AGENTS.md`; `rust/tests/status_projection.rs:99`; full suite result in section 4 | pass | Operator status gains a capacity array; routing, wire, model-discovery, and request shapes are unchanged; documentation and release-doc validation pass. |
| Formatting, strict Clippy in both profiles, no-default check, full serial suite, PostgreSQL targets, tooling, schema generation, release docs, and whitespace gates pass | Section 4 results | pass | Local macOS arm64 with local PostgreSQL 17.12; no hosted-CI run is claimed. |

## 3. Production implementation evidence

- **Storage.** `rust/assets/db/migrations/0090_capacity_policy.sql:8-56`
  adds `capacity_policy` with `key_kind` in `provider`,
  `provider_model`, and `account`, target-specific CHECK constraints,
  `max_concurrent` 0–100000, `queue_depth` 0–1024, `wait_budget_ms`
  0–60000, `enabled`, `updated_by`, `updated_at`, a unique key index, and
  insert/update/delete triggers that advance `routing_policy_state.revision`.
  `rust/assets/db/postgres/091_capacity_policy.sql:5-56` carries the paired
  PostgreSQL table, unique key index, and revision triggers.
- **Typed store.** `rust/src/db/routing_policy.rs:58-185` owns
  `CapacityKeyKind`, `CapacityKey`, `CapacityPolicy`, and
  `CapacityPolicyRow` with canonical key acquisition order
  (provider, provider/model, account); `:397-472` owns upsert and delete;
  `rust/src/db/domains/routing_policy.rs` adds the typed
  `set_capacity_policy` and `remove_capacity_policy` operations with audit
  rows and the canonical detail string; `load_rows` at
  `rust/src/db/routing_policy.rs:209` reads the snapshot rows.
- **Snapshot.** `rust/src/routing_policy.rs:30-48` defines
  `CapacityPermitPolicy`; `rust/src/routing_policy.rs:189-226` resolves the
  applicable permits for a provider/model/account in canonical order, joining
  the configured provider and provider/model keys with the account key, sorting
  by key, dropping disabled and zero-cap rows, and returning an empty list when
  no rows match.
  `CapacityKey`, `CapacityKeyKind`, and `CapacityPolicy` are re-exported
  from `rust/src/routing_policy.rs:23` so the routing boundary reads no
  database module.
- **Registry.** `rust/src/routing/capacity.rs:77-176` owns the process-owned
  `CapacityRegistry`: per-key active counts, maximum observed, a bounded FIFO
  waiter deque, a four-bucket inclusive wait histogram (≤10 ms, ≤100 ms,
  ≤1 s, >1 s), and an overflow counter. `acquire` at `:88-160` computes
  the canonical normalized permits and returns `CapacityAcquire::Acquired`,
  `Queued`, or `Overflow` with no partial admission. `promote_waiters`
  at `:315-349` reserves active counts before notifying a waiter;
  `CapacityLease` at `:372-410` releases idempotently through an atomic
  flag and `Drop`; `CapacityWait` at `:414-485` is cancellable and
  records timeout or completed wait metrics.
- **Selection and claim.** `rust/src/routing/router.rs:246-252` attaches and
  reads the registry. `select_and_claim_outcome` at `:554-574`,
  `select_and_claim_for_account_outcome` at `:584-598`,
  `resolve_capacity_wait` at `:600-626`, and
  `select_and_claim_for_account_with_capacity` at `:628-715` acquire
  synchronously while the selection lock is held, try priority tiers in order,
  retain a same-tier waiter before descending, cancel an earlier same-tier
  waiter when a later admission succeeds, and re-enter claim creation with
  the permit set matched at `:71`. `rust/src/routing/claim.rs:246-300` attaches
  capacity to the claim; `:313-400` releases capacity on rollback and active
  release; `:345-372` keeps the lease through durable publication; and
  `:440-460` releases both active and reserved permits through `release_all`.
- **Coordinator loops.** `rust/src/coordinator/finite.rs:820-831` and
  `rust/src/coordinator/streaming/coordinator.rs:277-290` turn
  `SelectionOutcome::Queued` into `resolve_capacity_wait` outside the
  selection lock; an excluded account joins the existing exclusion set and the
  loop reselects.
- **Runtime ownership.** `rust/src/runtime_lifecycle/process.rs:39` holds
  the registry on `ProcessRuntime`, `:255-258` exposes a clone, `:60`
  carries it into the generation builder, and `rust/src/runtime_lifecycle/generation.rs:772-790` passes
  it to both generation build paths, so a generation swap reuses the process
  registry. `rust/src/runtime_lifecycle/process.rs:489-503` projects the registry metrics into
  `RuntimeDiagnosticsSnapshot.capacity`.
- **Operator surface.** `rust/src/server/dashboard/admin.rs:710-786` owns
  the CSRF- and admin-gated `set_routing_capacity` and
  `remove_routing_capacity` handlers, with bounded integer parsing and
  mutation-error mapping; the routes are registered at
  `rust/src/server/mod.rs:1813-1817`. The renderer at
  `rust/src/server/dashboard/render/routing_policy.rs:148-313` renders the
  capacity table with upstream facts, enabled/disabled/zero-cap state, hidden
  key fields, and the revert form; `:20` is the capacity argument threaded
  from the dashboard renderer.
- **Status and dashboard.** `rust/src/operations/status.rs:159-182` defines
  `CapacityStatusSummary` and adds the `capacity` array to the status
  snapshot; `rust/src/runtime_lifecycle/diagnostics.rs:22-40` defines
  `CapacityDiagnostics` on the runtime diagnostics snapshot;
  `rust/src/server/health.rs:792-810` populates up to 256 key summaries; and
  `rust/src/server/dashboard/render/runtime.rs:223-272` renders the
  "Routing capacity" panel with the empty text "No capacity activity recorded."
  when no key has activity.
- **No cross-process coordination.** `rust/src/coordination/mod.rs:293` and
  `:740` retain the pre-existing shared PostgreSQL permit seam behind
  `#[allow(dead_code)]` with no production caller. Its comments now state
  that M003's caps are process-owned and the shared seam remains for a
  separate deployment-wide pass. No permit row is written by the production
  path, and no schema change was made to the v88 coordination tables.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
XDG_STATE_HOME="$TMPH/state" EGGPOOL_RUNTIME_DIR="$TMPH/runtime" cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_capacity -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy_enforcement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib routing::capacity -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_claims -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test schema_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy_enforcement loopback_capacity_hot_path_cost_against_the_baseline -- --ignored --nocapture --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<local-unix-socket-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --ignored --test-threads=1 --skip postgres_migrations_case_worker --skip postgres_migrations_case_cleanup
EGGPOOL_TEST_POSTGRES_URL=<local-unix-socket-disposable-database> cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --ignored --test-threads=1 --skip postgres_schema_manifest_case_worker --skip postgres_schema_manifest_case_cleanup
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/generate_postgres_schema.py --check
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
git diff --check
```

### Results

All commands above passed locally on macOS arm64 (darwin 25.6.0) against
the implementation commit.

- Formatting, strict Clippy in the default profile, no-default
  `cargo check`, and strict Clippy in the no-default profile: exit 0. The
  repository's no-default gate is the check/Clippy pair; no no-default test
  suite run is claimed.
- Isolated default serial workspace suite: 138 test binaries; 2,227 passed,
  0 failed, 50 ignored. The ignored set is the unchanged URL-gated,
  manual dashboard, asset-regeneration, and live-Ollama tests plus M003's
  `loopback_capacity_hot_path_cost_against_the_baseline` operational timing
  run, which is recorded separately below.
- Focused default runs: `routing_capacity` 10 passed; `routing_policy` 15
  passed; `routing_policy_enforcement` 6 passed with 1 ignored;
  `routing::capacity` unit tests 7 passed; `routing_claims` 13 passed;
  `database_compatibility` 15 passed; `build_manifest` 4 passed;
  `schema_manifest` 3 passed; `on_prem_admin_ui` 25 passed. The full
  suite's `coordinator_c009` (14), `coordinator_c011` (18), and
  `coordinator_boundaries` (6) targets also passed.
- PostgreSQL 17.12 over a local Unix socket with disposable databases:
  `postgres_migrations` 7 passed (v87 through v91 upgrade, empty to head
  then no-op, version-ahead refusal, concurrent migrators, rollback cases, and
  capacity-policy table/index/trigger assertions) with the 3 subprocess helper
  cases filtered; `schema_manifest_postgres` 2 passed (parity with the
  migrated baseline and live drift detection) with the 2 helper cases
  filtered. No hosted-CI run exists.
- Tooling: 638 passed, 1 skipped; ruff format and ruff check passed; pyright
  reported 0 errors; `generate_postgres_schema.py --check` reported
  "PostgreSQL schema artifacts match generated output"; release-docs
  validation returned `status: pass` for 0.8.3; `git diff --check`
  passed.

### Sustained-load cap observation

Fixture: one provider with two accounts, each key kind configured with
`max_concurrent = 2`, `queue_depth = 16`, and `wait_budget_ms = 5000`;
16 concurrent `execute_endpoint` requests per key kind against a loopback
upstream whose request takes 75 ms.

```text
provider:       configured cap 2, upstream max_active 2, requests 16,
                registry max_observed 2, active 0, queued 0, overflow 0,
                wait_count > 0
provider_model: configured cap 2, upstream max_active 2, requests 16,
                registry max_observed 2, active 0, queued 0, overflow 0,
                wait_count > 0
account:        configured cap 2, upstream max_active 2, requests 16,
                registry max_observed 2, active 0, queued 0, overflow 0,
                wait_count > 0
```

### Hot-path timing

Method: `loopback_capacity_hot_path_cost_against_the_baseline` with
N = 200 warm serial requests over loopback in a debug build; baseline runs
with no capacity rows and the comparison runs with one provider cap. Local
measurement, not a production or release benchmark.

```text
baseline empty-capacity: p50=10.981042 ms  p95=11.661042 ms  mean=11.094677 ms
provider cap:            p50=11.030416 ms  p95=12.527833 ms  mean=11.230129 ms
delta:                    p50=+0.049 ms    mean=+0.135 ms
```

### Guard observations

- The routing selection-boundary guard failed when `CapacityKey` was imported
  from `crate::db::routing_policy` inside `rust/src/routing/capacity.rs`;
  re-exporting the key from `rust/src/routing_policy.rs` restored the guard
  and the focused tests before the final tooling run.
- The deployment-profile vocabulary guard matched `resolve_capacity_wait` as
  the deployment-posture token `resolve_capacity`; the guard now matches whole
  identifiers, and the final tooling run passes.
- The PostgreSQL test-gating guard records the renamed
  `postgres_existing_v87_upgrades_through_v91` test; the final tooling run
  passes.
- The migration checksum inventories contain the new v90 and v91 files, and
  the manifest head is v90 SQLite and v91 PostgreSQL.

## 5. Invariant review

- **Deterministic, load-based selection.** Selection still orders candidates
  by the existing load-based score and rank tiers. Capacity is an eligibility
  outcome after tiering; it never adds a score or advances a candidate's
  priority.
- **Selector cannot pin an account or bypass health, quota, or capacity.**
  `select_and_claim_for_account_with_capacity` acquires the concrete
  candidate's applicable keys inside the same selection; the semantic selector
  path is unchanged and cannot name an account.
- **The selection lock stays the atomic boundary.** Capacity acquisition
  inside `rust/src/routing/router.rs:554-715` is a synchronous counter
  update and queue check; no await, SQLite query, network call, or queue wait
  enters the lock. The wait runs in the coordinator loops at
  `rust/src/coordinator/finite.rs:820-831` and
  `rust/src/coordinator/streaming/coordinator.rs:277-290`.
- **Capacity with the claim or not at all.** `acquire` at
  `rust/src/routing/capacity.rs:88-160` normalizes and checks every
  applicable key before mutating any active counter; a blocked key returns
  without a claim or a partial permit set.
- **Canonical multi-key order.** Key kinds order provider, provider/model,
  then account, and each key is sorted and deduplicated in
  `normalized_permits` at `rust/src/routing/capacity.rs:261-276`; the
  opposite-order test at `:747` completes both requests.
- **Queued work holds no claim and no selection lock.** `SelectionOutcome`
  for a queued request returns `CapacityWait` from `resolve_capacity_wait`
  at `rust/src/routing/router.rs:600-626`; cancellation and drop remove
  the waiter through `rust/src/routing/capacity.rs:414-485`.
- **Absent versus failure.** Absent rows leave the permit set empty and
  reproduce baseline decisions (`rust/tests/routing_capacity.rs:722`); an
  unreadable routing-policy store returns the typed unavailable result before
  selection; a disabled row or zero `max_concurrent` contributes no permit.
- **One immutable snapshot per request.** The M001 snapshot carries the
  capacity rows and is read once for admission; a later edit affects the next
  request, not an in-flight one.
- **No cross-process coordination and no adaptive cap learning.** The registry
  lives on `ProcessRuntime` at `rust/src/runtime_lifecycle/process.rs:39`,
  the shared PostgreSQL permit seam remains behind `#[allow(dead_code)]` at
  `rust/src/coordination/mod.rs:293` and `:740`, and no learning,
  recency, or capping heuristic exists.
- **Migrations stay append-only.** `0090_capacity_policy.sql` and the paired
  `091_capacity_policy.sql` are additive; earlier migrations, the v87
  PostgreSQL baseline, and checksums for earlier files are untouched.
- **Tests are serial and synchronized.** All Rust suites ran with
  `--test-threads=1`; concurrency and overflow tests synchronize on
  observable registry, barrier, and upstream-active transitions, not fixed
  sleeps.

## 6. Failure and recovery review

- A capacity refusal returns after the candidate is selected but before
  submission; the claim is never created, so no claim release is needed. If a
  claim exists, `rust/src/routing/claim.rs:313-400` releases the capacity lease on
  rollback or active release, and `:440-460` releases both active and
  reserved permits on terminal release.
- Permit lease release is idempotent through an atomic flag at
  `rust/src/routing/capacity.rs:378-410`; a repeated release or a double
  drop cannot decrement another request's count. A wait that is cancelled or
  dropped removes its waiter and releases any grant reserved before
  notification.
- A wait budget timeout records the wait and overflow in
  `rust/src/routing/capacity.rs:306-313` and `:461-474`, removes the
  waiter, and returns the blocked account to the coordinator exclusion set;
  the loop reselects another candidate rather than retrying the same full key.
- A request waiting in the queue holds a generation lease; its retirement is
  delayed by at most the wait budget. The documentation records that
  consequence, and no wait survives the request's terminal cancellation.
- A process restart loses all active counters and waiters by design. No
  request survives a restart, and durable capacity rows are re-read through
  the M001 snapshot path; no stale counter is persisted.
- A generation swap shares the process-owned registry through
  `rust/src/runtime_lifecycle/process.rs:255-258` and
  `rust/src/runtime_lifecycle/generation.rs:772-790`; waiters admitted before the swap drain under the
  cap they admitted with, and no second registry is created.
- No database transaction or row lock spans provider, stream, or file I/O:
  capacity state is in memory, and the durable policy row is read only during
  snapshot load.
- Malformed or out-of-range operator input is refused before the write by
  `rust/src/server/dashboard/admin.rs:789-800` and by SQLite CHECK
  constraints; a forged or missing CSRF token or a non-admin principal is
  refused before the handler runs, and no audit row is written.

## 7. Migration and compatibility review

- SQLite migration 90 is additive and forward-only; PostgreSQL migration 91 is
  its paired additive migration under ADR-0042. A fresh database migrates to
  the head; a populated v77 database upgrades through v90 and v91; the chain
  is contiguous and ends at the manifest head. Checksums, schema manifest, and
  runtime manifest are re-locked together.
- Existing capacity rows are not rewritten by the migration. There is no
  downgrade; the rollback is restoring a pre-v90 backup or reverting the
  implementation commit. A delete of a capacity row restores the previous
  inherited behavior, like the other operator policy rows.
- No configuration leaf is added or removed; `models.expose_mode` stays
  inert and parsed as before. No public protocol, wire codec, request shape,
  or model-discovery shape changes; the operator status snapshot adds the
  `capacity` array, and its offline fallback test still passes
  (`rust/tests/status_projection.rs:99`).
- The existing PostgreSQL shared-capacity tables from the v88 coordination
  schema are untouched by this milestone. The shared permit seam remains
  unused in production; there is no second permit schema and no runtime
  fallback to SQLite shared state.
- Legacy behavior with no capacity rows is unchanged: empty policy decisions
  are asserted in `rust/tests/routing_capacity.rs:722`, and the full
  workspace suite passes with all pre-existing policy, admission, and routing
  tests unchanged.

## 8. Security review

- Every capacity mutation uses the existing admin gate and CSRF middleware; the
  two routes are in the admin route-fencing test at
  `rust/tests/on_prem_admin_ui.rs:2111`. A refused mutation writes no
  row and no audit entry.
- Each committed mutation writes one audit row through the shared
  `routing_policy_audit` table with actor, action, target kind, canonical
  target id, and a bounded detail string; no credential, prompt, body, or cache
  key enters the audit table or diagnostics.
- Capacity rows hold only key identifiers, integer limits, enabled flag,
  updater id, and timestamps; no secret column exists. Identifiers are
  length-bounded in the service and in CHECK constraints, and the renderer
  escapes every key identifier and hidden field
  (`rust/src/server/dashboard/render/routing_policy.rs:542`).
- DoS bounds are explicit: active counts are bounded by `max_concurrent`
  (0–100000), queue entries per key by `queue_depth` (0–1024), wait by
  `wait_budget_ms` (0–60000); overflow is immediate when the queue is
  full; wait samples are a fixed four-bucket histogram and metrics are bounded
  to at most 256 keys in the status projection.
- The capacity surface is operator-only; no unauthenticated or member route
  reads or mutates it. Diagnostics expose counts and key identifiers only and
  are secret-free by construction.

## 9. Documentation and operations

- `architecture/deep-dive-routing.md` documents the v90 capacity store,
  snapshot resolution, registry, canonical order, queue wait, overflow rule,
  and operator surface; `architecture/deep-dive-runtime.md` records the
  process-owned registry and generation-sharing consequence;
  `architecture/deep-dive-database.md` records the v90/v91 migration pair,
  schema census, and process-owned scope; `docs/deployment.md` explains how to
  set a cap, what overflow and wait mean, the generation-lease consequence,
  and what the status metrics report; `AGENTS.md` records the migration range
  and capacity conventions; `CHANGELOG.md` carries the operator-visible
  entry under `[Unreleased]`.
- Operators configure caps on the routing-policy page at
  `/admin/routing/capacity` and remove them at
  `/admin/routing/capacity/remove`; `eggpool status` and the dashboard
  runtime page report active, maximum observed, queued, wait-bucket, and
  overflow counts. The recorded procedure for loopback timing is the ignored
  `loopback_capacity_hot_path_cost_against_the_baseline` test.
- The documentation validator reports `status: pass` for seven documents and
  0.8.3, and the PostgreSQL schema generator check reports that generated
  schema artifacts match the manifest.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Capacity is process-owned; a multi-process or multi-node deployment multiplies one configured cap by the number of processes, and no shared permit, shared queue, or node-lease fence exists | M003 does not provide a deployment-wide safety limit; the shared permit seam in `rust/src/coordination/mod.rs:293` has no production caller | Keep the process-owned statement in operator documentation; a deployment-wide shared cap requires a separate registered plan and an ADR-0042 paired-migration decision. |
| low | No direct test asserts the populated capacity rows rendered by the status snapshot or the dashboard panel; the registry metrics, propagation types, and empty state are exercised by the full suite and code review | A renderer or projection regression could change or drop the capacity panel without a failing test | Add a focused renderer or status assertion when the panel is next changed. |
| low | Hosted CI was not run in this session; all evidence is local macOS arm64 with local PostgreSQL 17.12 | A hosted-runner-specific failure in workflow wiring or a platform-specific test ordering issue would not have been observed here | Run the repository CI check job on the commit when available; the local results and tooling guards remain the closure evidence. |
| low | The loopback hot-path comparison is a warm serial debug measurement with N = 200, not a release or production benchmark | The measured +0.049 ms p50 and +0.135 ms mean deltas are local observations, not a published performance guarantee | Keep the measurement labelled local; rerun against the release binary only when a performance decision needs it. |
| low | No `--no-default-features` test run was executed; the repository's no-default gate is `cargo check` plus strict Clippy | A no-default-only test failure would not be observed by those two gates | Run the no-default workspace test suite when a change touches no-default test behavior; both configured no-default gates pass here. |

No critical or high finding remains, and no open corrective plan is required
for M003.

## 11. Roadmap disposition

Milestone 3 is closed. M002 remains blocked on its own implementation plan;
M001's closure records remain as written. No successor is registered in this
subsystem. The milestone's stated boundary — process-owned coordination and no
adaptive capping — is met, and no regression of the selection, claim,
snapshot, migration, or operator invariants was found.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the Routing policy and capacity row records M003
  closed through this record, with migration v90, the process-owned registry,
  coordinator wait/reselect, operator CRUD/audit, status metrics, and loopback
  evidence; M002 remains blocked on its implementation plan.
- `plans/subsystems/routing-policy-capacity-roadmap.md`: the milestone
  status table row 3 links this record and changes its status to closed with
  blockers "None; closed."
- `plans/closure/routing-policy-capacity/003-status.md`: this record.
