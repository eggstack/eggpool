# Routing Policy and Capacity Milestone 003 — Concurrency caps, bounded queue, and time-based overflow

Status: implemented

Repository baseline: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/routing-policy-capacity-roadmap.md#milestone-3--concurrency-caps-bounded-queue-and-time-based-overflow`

Long-term requirements:

- `plans/000-long-term-specification.md` — deterministic, load-based selection; generation-owned execution; single SQLite gate
- `plans/001-terminology-and-domain-model.md` — provider, account, and model identity

Applicable ADRs:

- None required as scoped. The roadmap records that M001-M003 add durable policy rows, an admin surface, and a capacity layer without changing reload classification, authentication semantics, generation or lease ownership, or a public protocol.
- Stop condition: if a cap ever needs to change lease ownership or widen a public compatibility surface, stop and write the ADR.

Primary class: capability

## 1. Objective

An operator can cap concurrent upstream work at three granularities — one provider, one provider/model pair, and one provider account — with a bounded queue and a wait budget. Excess work waits only briefly; after the budget it overflows to another eligible candidate instead of failing or stalling. The cap protects an upstream that tolerates few concurrent requests while leaving other models and providers at their own capacity.

## 2. Why this milestone is ready

- Hard dependency M001 is closed through M004: the revision-triggered policy store, the immutable per-request snapshot, and the admin policy surface exist.
- The M001 plan established the store and snapshot pattern and the admin conventions this milestone extends. M002 is a soft dependency only; rank ordering applies among eligible candidates and does not gate capacity.
- `ProviderModelIdentity` already carries both `provider_id` and `model_id`, and the catalog already exposes provider-model pairs, so the per-model key needs no new identity type.
- Interface dependencies are stable: claim acquisition and release, the coordinator exclusion-and-reselect loops, and the provider transport's physical connection bound.

## 3. Current implementation evidence

- `rust/src/routing/router.rs` takes the selection lock before building candidates and acquiring a claim. Selection is the atomic synchronous boundary.
- `rust/src/routing/claim.rs` owns the claim; finalization persists durable results before release, and cancellation releases through the same terminal path.
- `rust/src/coordinator/finite.rs` and `rust/src/coordinator/streaming/coordinator.rs` re-enter selection in retry loops with an exclusion set. That is the only place a wait-and-reselect can live.
- `rust/src/providers/transport.rs` describes `max_connections` as a bound on live physical connections and applies it in the transport. It is not a logical per-provider concurrency cap.
- `rust/src/config.rs` bounds `routing.wire_negotiation.max_concurrent_per_provider` to 1-8, and `rust/src/coordinator/wire_resolver.rs` applies it to negotiation permits only. It is not a request cap.
- `rust/src/quota/state.rs` checks request, token, and cost capacities for eligibility; `rust/src/quota/scorer.rs` adds an in-flight score penalty. Neither is a concurrency ceiling.
- `rust/src/providers/client_pool.rs` holds the immutable nested provider/account topology. No semaphore exists there.
- `rust/src/server/middleware.rs` acquires a generation lease for inference admission and `rust/src/runtime_lifecycle/lease.rs` releases it on drop, so any queue wait lengthens that lease.
- The only provider-keyed concurrency gate is `wire_resolver.rs`'s `ProviderGate`, which bounds negotiation attempts and is released once resolution finishes; nothing bounds a provider for a request's lifetime. There is no per-account cap, no per-provider cap spanning a request, no per-provider-model cap, no request queue, and no wait budget anywhere in the tree.

## 4. Invariants that must not regress

- Selection stays deterministic and load based; a capacity exclusion is a documented, ordered eligibility outcome and never a silent reordering.
- The semantic selector still cannot pin an account or bypass health, quarantine, quota, or capacity.
- The selection lock stays the atomic boundary; no await, no SQLite, no network, and no queue wait enters it.
- Capacity is acquired with the claim or not at all. A request that cannot acquire every applicable key acquires none.
- Multi-key acquisition uses one canonical order so two requests that share keys cannot deadlock.
- A queued request holds no claim and no selection lock; cancellation removes it without leaking a permit or a waiter.
- Absent policy rows mean inherit. An unreadable store fails closed with the existing typed unavailable outcome rather than admitting uncapped.
- One immutable snapshot per request; a cap edit does not change an in-flight decision.
- No cross-process coordination and no adaptive cap learning.
- Migrations stay append-only; v69 and its checksums are not edited.

## 5. Scope

### In scope

- Three capacity key kinds in the policy store: provider, provider/model, and provider account.
- A process-owned capacity registry with per-key active counters, bounded FIFO waiters, and metrics.
- Acquisition as part of the claim, with a deadlock-free canonical order.
- Queue wait outside the selection lock and outside any claim, with a bounded wait budget.
- Overflow to another eligible candidate on budget expiry, descending rank only after the same rank has no capacity.
- Cancellation, reload drain, and operator editing with audit.
- Loopback evidence of the cap and of hot-path cost.

### Explicitly out of scope

- Cross-process or multi-node coordination.
- Adaptive or learned caps.
- Per-member downstream rate tiers (public-deployment M012); those are admission decisions, not routing capacity.
- Changing quota formulas, EWMA estimation, health, backoff, or quarantine.
- Changing the provider transport's physical connection bound or wire-negotiation permit.
- Admission-level global queueing.
- Upstream request-rate and token-rate caps. Concurrency is a count of live work; a request rate needs a window and a token rate needs measured tokens rather than a requested-token proof, so both are a separate design.

## 6. Required production changes

### Storage

- Append-only migration (v78, or the next free version at implementation time) adding a `capacity_policy` table keyed by `(key_kind, provider_id, model_id, account_name)` where `key_kind` is `provider`, `provider_model`, or `account`; nullable columns follow the key kind; `max_concurrent` is non-negative with zero meaning disabled; `queue_depth` and `wait_budget_ms` are bounded; `enabled`, `updated_by`, and timestamps are present.
- Reuse `routing_policy_audit` from the M001 migration rather than adding a second audit table: its `target_id` allows 512 characters, which holds a bounded composite key, and one table keeps the policy trail in one place. Add a separate table only if review finds the composite key cannot be bounded.
- Revision triggers follow the M001 pattern so the existing snapshot invalidates.
- `checksums.json` and the runtime manifest are re-locked together.

### Snapshot

- Extend the M001 policy snapshot with the capacity rows, resolved once per request. No second read inside selection.
- Resolution computes the effective permit set for a candidate: account key always, provider key when configured, provider/model key when configured. The effective ceiling for each key is the configured value; the plan must state whether two keys of the same kind can conflict and how the more specific one wins.

### Registry

- A process-owned `CapacityRegistry` in a new module beside `rust/src/routing/`, keyed by the same three kinds, holding an active count, a bounded FIFO of waiters, and bounded metrics per key.
- Acquire is synchronous and non-blocking from the selection path. It registers interest and either admits or returns a capacity outcome carrying the key and the wait budget.
- Release is idempotent and tied to claim release and terminal settlement, including cancellation and error paths.

### Coordinator

- On a capacity outcome, the coordinator releases the claim, waits outside the lock up to the wait budget, then re-enters the existing exclusion-and-reselect loop. A full queue overflows immediately.
- Waiting is cancellable and observable. A disconnect removes the waiter and releases nothing, because nothing was acquired.
- Reload: a generation swap must not strand waiters. Waiters drain under the cap they admitted with, and the retirement consequence is documented.

### Operator surface

- One capacity section on the existing policy page with create, edit, disable, and delete for each key kind, CSRF-protected and audited.
- Show the upstream fact beside the cap so the operator can see what the cap deviates from.
- Expose depth, wait distribution, and overflow counts per key through the existing status and runtime surfaces.

## 7. Ordered work packages

### Work package A — Store and snapshot

Intent: durable caps that survive restart and inherit when absent.

Acceptance evidence: create, edit, disable, delete; a fresh database and a v77 upgrade migrate; an absent row admits as today; an unreadable store fails closed.

### Work package B — Registry and single-key acquisition

Intent: a hard cap on one provider under sustained load.

Acceptance evidence: a loopback sustained-load run never exceeds the configured count for a provider; metrics report the observed maximum.

### Work package C — Multi-key acquisition order

Intent: provider, provider/model, and account caps compose without deadlock or partial acquisition.

Acceptance evidence: two requests sharing two keys in opposite orders both complete or both refuse, never deadlock; a partial acquisition is impossible by construction and by test.

### Work package D — Bounded queue, wait budget, and overflow

Intent: brief waits absorb bursts; long waits spill to another candidate.

Acceptance evidence: a request exceeding the budget is excluded for that attempt and reselected; a full queue overflows immediately; rank descends only after the same rank has no capacity.

### Work package E — Cancellation, reload drain, and permit-leak proof

Intent: no stranded waiter and no leaked permit across disconnects, errors, and generation swaps.

Acceptance evidence: every terminal path releases exactly once; a cancelled waiter leaves no entry; a reload drains waiters under their admitted cap.

### Work package F — Operator surface, metrics, and evidence

Intent: the operator can see and bound the layer.

Acceptance evidence: admin render, audit rows, status metrics, and loopback hot-path cost recorded in the closure.

## 8. Failure, cancellation, restart, contention semantics

- A capacity refusal happens after a claim, so the claim must be released before waiting; the existing terminal path is the only release authority.
- A permit is released exactly once, on success, failure, cancellation, and disconnect. The registry must be immune to a double release.
- A process restart loses all counters and waiters. No durable capacity state exists, because no request survives a restart; startup crash reconciliation already converges durable request state.
- A queue wait holds a generation lease, delaying retirement. The bound is the wait budget, and the documentation states the consequence.
- The selection lock is never held across an await. Capacity acquisition inside it is a counter increment or a refusal, nothing more.
- Contention tests synchronize on an observable registry transition or a product invariant under a bounded timeout, never on fixed sleeps.

## 9. Compatibility and migration

- Additive tables only. No configuration key is added, changed, or removed.
- An installation with no capacity rows produces identical routing decisions and identical diagnostics.
- Existing exclusion reason codes stay stable; capacity adds new bounded codes.
- No public protocol change. `/v1/models` and request shapes are untouched.

## 10. Required tests

- Unit: effective permit resolution per key kind; the canonical order; bounded queue insertion and overflow; idempotent release.
- Integration, `rust/tests/routing_claims.rs`: a capacity refusal releases the claim; a permit is not leaked on cancellation; a wait preserves no claim.
- Integration, `rust/tests/routing_domain.rs` or a new focused target: sustained concurrency never exceeds a provider cap; a provider/model cap is independent of its provider cap; an account cap applies across models.
- Contention: two requests acquiring overlapping keys in opposite orders; a full queue; a wait expiry that overflows and re-selects.
- Reload: waiters drain under the admitted cap; no permit survives a generation swap incorrectly.
- Operational: a loopback run recording hot-path cost against the baseline.
- Migration: empty database and v77 upgrade; checksum and manifest guards.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test routing_claims -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_domain -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_c009 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_c011 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_boundaries -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- `architecture/deep-dive-routing.md`: the registry, the acquisition order, the queue, and the overflow rule.
- `architecture/deep-dive-runtime.md`: the lease-retirement consequence of a wait.
- `docs/deployment.md`: how to set a cap, what overflow means, and what the metrics report.
- `CHANGELOG.md`; `AGENTS.md` migration range.

## 13. Acceptance criteria

- Concurrent upstream work never exceeds the configured cap for any key under sustained load.
- A third configured granularity, provider/model, works independently of the provider cap.
- A queued request holds no claim and no selection lock, and cancellation leaves no waiter or permit.
- A request over the wait budget is excluded for that attempt and reselected.
- Queue depth is bounded and a full queue overflows immediately.
- With no capacity rows, decisions and diagnostics are identical to the baseline.

## 14. Stop conditions

- Stop if a cap would require holding the selection lock across an await or a database read.
- Stop if multi-key acquisition cannot be made deadlock-free with a canonical order.
- Stop if a permit cannot be released exactly once on every terminal path.
- Stop if the work needs cross-process coordination, a new dependency, or a public protocol change.
- Stop if loopback evidence shows a hot-path regression the milestone cannot bound.

## 15. Closure evidence required

- Focused and full serial results, labeled local or CI.
- The sustained-load cap observation per key kind, including the observed maximum against the configured cap.
- The cancellation, queue-full, wait-expiry, and reload-drain outcomes with registry state.
- Hot-path cost against the baseline, recorded from a loopback run.
- A statement that no cross-process coordination and no adaptive capping exists.

## 16. Handoff notes

- Rust tests are serial. Run the routing, coordinator, and migration targets before the workspace suite.
- Do not add a semaphore to `providers/client_pool.rs`; that module owns transport topology, not logical capacity.
- Do not reuse `routing.inflight_penalty` as a cap; it is a score.
- Keep the registry process-owned; a generation swap must not duplicate it.
- Every new exclusion reason string is bounded and secret-free.
