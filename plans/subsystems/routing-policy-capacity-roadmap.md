# Routing Policy and Capacity Roadmap

Status: active

Long-term references:

- `plans/000-long-term-specification.md` — end-state invariants and ownership boundaries
- `plans/001-terminology-and-domain-model.md` — provider, account, and model identity
- `plans/002-long-term-roadmap.md` — sustaining work preserves a working proxy and current compatibility
- `plans/003-planning-process.md` — evidence-gated milestones and bounded implementation plans

Related ADRs:

- None required for M001–M003 as scoped. The milestones add durable policy rows, an admin policy surface, and a capacity layer without changing reload classification, authentication semantics, generation/lease ownership, or a public protocol.
- Stop for architecture review if a milestone treats the policy store as a second configuration authority rather than a documented override layer, introduces a competing ranking authority, or changes lease or queue ownership.

## 1. Purpose and ownership boundary

This subsystem owns operator routing policy and the capacity controls that act on
it:

- `rust/src/routing/` policy consumption: enablement, rank, active windows, and
  capacity eligibility, without changing the selection transaction's invariants.
- A process-owned immutable policy snapshot and its durable store.
- Discovery projection: consolidated model names versus provider-qualified names.
- Per-provider, per-model, and per-account policy rows: enablement, rank,
  metadata overrides, active windows, concurrency caps, queue bounds, and
  overflow budgets.
- The admin policy surface under `rust/src/server/dashboard/`, following the
  existing presentation and CSRF conventions of the closed dashboard
  subsystem without reopening it.

It consumes `rust/src/catalog/` provider-model facts, `rust/src/quota/` and
`rust/src/health/` as inputs, and `rust/src/config.rs` as the declarative
baseline. It does not own provider transport, wire adaptation, request
admission, retries, the semantic selector protocol, generation and lease
lifecycle, or generation-owned claim accounting.

The routing-selection roadmap remains the owner of selection-path performance
and correctness. Its non-goals exclude fairness, capacity, priority, and
pinning changes, which is why this work is a separate workstream that composes
with it rather than extending it.

## 2. Work classification

### Invariants

- Routing stays deterministic and load/quota/health based, never cost based.
  A rank expresses operator preference, not price.
- Semantic model selection remains before provider/account selection and still
  cannot pin an account or bypass health, quarantine, quota, or capacity.
- The selection lock remains the atomic boundary; no provider, SQLite,
  filesystem, or network await enters it.
- One immutable policy snapshot is captured per request and never re-read
  inside selection.
- Policy absence and policy failure are distinct: absent rows fall back to
  upstream or config defaults, while an unreadable snapshot fails closed.
- Ordered diagnostics stay deterministic; bounded reason codes stay stable and
  secret-free.
- Migrations are append-only; prior migration files, checksums, and the
  selection transaction's public compatibility surfaces are not rewritten.
- Every existing configuration key remains parseable; deprecation is documented,
  not enforced by removal.

### Capabilities

- M001: operators switch exposure modes, disable a model at one provider,
  override model metadata, and revert to the upstream default from the admin
  panel; the policy survives restart.
- M002: operators rank providers per model with ties, and restrict a provider or
  a provider's model to UTC active windows.
- M003: operators cap concurrency and queue depth per provider, per provider
  model, and per account, and set a wait budget after which requests overflow to
  another provider or rank.

### Infrastructure

- Additive v69 policy tables with revision triggers.
- A process-owned policy snapshot service with a bounded revision cache.
- An admin write path with audit rows.
- A capacity registry with per-key counters, bounded queues, and metrics.

### Polish

- Queue depth and wait diagnostics.
- Next-open timestamps for window exclusions.
- Policy revision visibility in status and diagnostics.

## 3. Non-goals

- No cost- or price-aware ranking.
- No change to quota formulas, EWMA estimation, health policy, quarantine
  semantics, or backoff policy.
- No change to the semantic selector protocol, fingerprint, or affinity cache.
- No removal of `models.expose_mode` or any other parseable configuration key.
- No per-request database write and no policy poller task; freshness comes from
  the revision read the snapshot service already performs.
- No new dependency: active windows are UTC-only until a separate decision adds
  a timezone database.
- No multi-process or cross-host queue coordination; EggPool remains a single
  serving process.
- No dashboard redesign and no reopening of closed subsystem milestones.
- No provider pinning through policy: rank orders candidates, it never forces an
  account.

## 4. Current state

Repository evidence at baseline `4a819a6536b17ec2b51d8c2dcaebd72c8511d5b6`:

- Discovery lists canonical model ids only. `ModelCatalogCache::exposed_model_ids`
  returns the model-keyed set, and `discovery_model_ids` adds virtual models.
  `models.expose_mode` is validated as `union`, `intersection`, or
  `healthy_union` and classified live, but no runtime consumer reads it.
  `models.collapse_models` is consumed only by client-config projection in
  `rust/src/operations/integrations.rs`.
- `provider/model` addressing is parsed by `parse_model_provider` and enforced
  by the `wrong_provider` exclusion, but it is never advertised.
- Provider priority is global: `ProviderConfig::routing_priority` becomes the
  candidate tier and sorts before load. Fairness rotates only the near-tied top
  band. No per-model rank, and no capacity-aware tier selection, exists.
- There is no per-account concurrency cap or request queue.
  `NetworkConfig::max_connections` is a transport pool bound,
  `routing.inflight_penalty` is a soft score, and
  `routing.wire_negotiation.max_concurrent_per_provider` governs negotiation
  only. `user_budget.max_concurrent` is per user, not per provider.
- Metadata overrides already follow the required shape:
  `ModelCatalogCache::apply_overrides` resolves provider override, then global
  override, then the upstream row, and records a source tag per field. It covers
  limits, capabilities, and pricing today.
- `rust/assets/db/migrations/0058_model_policy.sql` and
  `ModelPolicyService::snapshot` establish the revision-trigger, bounded-cache,
  immutable-snapshot pattern this roadmap reuses. `0058` is model
  authorization; it is not routing policy.
- The migration inventory holds 68 files. `rust/build.rs` generates the
  embedded manifest and fails the build when a SQL file is absent from
  `rust/assets/db/migrations/checksums.json` or the counts differ.
- Admin mutation today covers users, profiles, and budgets only. Accounts and
  models pages are read-only. `user_admin_audit.target_id` is limited to 128
  characters, while model ids are allowed 512, so policy audit cannot reuse that
  table for a `provider/model` key.
- An inference request holds a generation lease from `server/middleware.rs`
  admission through completion. Any queue wait therefore delays retirement of
  the generation it admitted against.

## 5. Target architecture

- **Store.** An additive v69 schema: a singleton policy state row carrying the
  exposure mode, strategy, and a monotonic revision; per-model policy rows
  (enablement and rank); per-account queue policy rows; active-window rows;
  metadata override rows; and a dedicated policy audit table. Every mutating
  table carries insert, update, and delete triggers that bump the singleton
  revision.
- **Snapshot.** A process-owned `RoutingPolicyService` reads the revision once
  per request, returns a cached `Arc` when it matches, and otherwise rebuilds an
  immutable snapshot in one transaction. The snapshot is resolved during
  admission, before selection, and passed into routing facts. No store access
  happens inside the selection lock.
- **Precedence.** Policy row, then configuration baseline, then upstream fact.
  Absence of a row means "inherit", which is what makes revert a delete.
- **Eligibility.** The enable, window, and capacity gates extend
  `build_eligible_candidates` in a documented order after credentials and
  provider match. Rank replaces the provider-priority tier only when a row
  exists; one sort key, never two competing authorities.
- **Capacity.** A process-owned registry keyed by provider, by provider and
  model, and by account holds an active counter, a bounded FIFO of waiters, and
  per-key metrics. Every applicable key intersects, and the most specific key
  never widens a broader one. Capacity is acquired synchronously with the claim
  or not at all; waiting happens in the coordinator outside the lock and outside
  any claim, and expiry re-enters the existing exclusion-and-reselect loop.
- **Operator surface.** One policy page and admin POST routes, CSRF-protected,
  admin-scoped, and audited. The page renders upstream facts beside overrides so
  an operator can see what they are deviating from.

## 6. Dependency graph

- M001 — no hard dependency. Interface dependency on `ProviderModelIdentity`
  and `apply_overrides` (catalog facts and the override shape), on
  `RoutingRequestFacts` admission, and on the `0058` revision-snapshot pattern.
  Soft dependency on the closed dashboard subsystem's presentation conventions.
- M002 — hard dependency on M001 for the store, snapshot, and admin surface.
  Interface dependency on the eligibility gate ordering and the fairness scope
  key. Soft dependency on M003 only for capacity-aware tier selection.
- M003 — hard dependency on M001. Soft dependency on M002 when rank and
  overflow interact. Interface dependency on claim release semantics and the
  coordinator's exclusion set. Operational dependency on loopback evidence that
  the capacity layer does not meaningfully regress the hot path.

## 7. Milestones

### Milestone 1 — Policy store, exposure modes, and per-model controls

Class: capability

Objective: Move routing policy into an additive v69 store with an immutable
per-request snapshot, expose a consolidated-versus-separate discovery mode,
allow per-provider-model enablement, allow metadata overrides with
revert-to-upstream, and give operators an admin surface for all of it.

Dependencies: no hard dependency. Interface on catalog provider-model facts and
the existing override/source-tag shape. Soft on dashboard presentation
conventions. Operational: none.

Deliverable boundary: the v69 schema and triggers, the policy repository, the
snapshot service and its admission wiring, the enablement gate, the discovery
projection, the metadata overlay, the admin page and audit rows, and the
documentation that records the precedence. Selection order does not otherwise
change; rank, windows, and capacity remain absent.

User or operator value: switch how models are advertised without editing files,
hide one model at one provider, correct metadata and revert it, and see every
change audited. No-row installs behave exactly as before, and the policy
survives restart.

Exit conditions:

- `/v1/models` lists canonical ids in consolidated mode and provider-qualified
  ids in separate mode, with the response shape unchanged.
- A disabled provider-model pair is never selected for that model, and the
  exclusion carries its own bounded reason code.
- A metadata override is visible with a source tag, and deleting the row
  restores the upstream value.
- Policy snapshot failure returns a typed unavailable outcome rather than
  silently ignoring a disable.
- Every mutation writes exactly one audit row; non-admin and CSRF failures write
  none.
- Restart preserves rows; a fresh database and a v68 upgrade both migrate
  cleanly; the checksum guard passes.
- An install with no policy rows produces the same routing decisions and
  discovery output as the baseline.

Deferred work: rank and active windows (M002); concurrency caps, queue, and
overflow (M003); named timezones; removal of the deprecated
`models.expose_mode` key; migrating TOML metadata overrides into the store.

### Milestone 2 — Per-model ranks and active windows

Class: capability

Objective: Let operators rank providers per model with ties, and restrict a
provider or a provider's model to declared UTC active windows, both evaluated
from the immutable request snapshot.

Dependencies: hard on M001 (store, snapshot, admin surface). Interface on the
eligibility gate ordering and the fairness scope key. Soft on M003 for
capacity-aware tier selection.

Deliverable boundary: per-model rank policy with a single effective tier and a
documented tie rule; UTC window evaluation with an injected clock; next-open
diagnostics; admin editing for both. Capacity-aware tier selection remains
M003's; M002 rank ordering applies among eligible candidates only.

User or operator value: preferred providers serve first, equal ranks share
load, and providers that are only available during certain hours stop receiving
requests outside them.

Exit conditions:

- A per-model rank overrides the provider-global priority for that model only,
  and equal ranks share through the existing near-tie fairness band.
- Windows are evaluated once per request from the snapshot; outside them the
  candidate is excluded with a bounded reason and the next opening instant.
- Day masks, midnight wrap, and multiple windows behave as specified; UTC only,
  and a named timezone is rejected rather than silently misread.
- Rank and window changes are audited and take effect without a restart.

Deferred work: capacity-aware tiering (M003); named timezones; per-account
windows; window-aware prewarming or scheduling.

### Milestone 3 — Concurrency caps, bounded queue, and time-based overflow

Class: capability

Objective: Enforce concurrency caps per provider, per provider model, and per
account, with a bounded queue, and overflow a request to another candidate after
a configurable wait budget, preferring the same rank before descending.

Dependencies: hard on M001. Soft on M002. Interface on claim release semantics
(`rust/src/routing/claim.rs`) and the coordinator exclusion set
(`rust/src/coordinator/finite.rs`, `rust/src/coordinator/streaming/coordinator.rs`).
Operational on loopback evidence of hot-path cost.

Deliverable boundary: the capacity registry over three key kinds (provider,
provider and model, account) with the most specific applicable cap winning and
every applicable cap intersecting; bounded per-key queues; the wait budget and
overflow behavior; cancellation on disconnect; queue metrics; and admin editing.
No cross-process coordination and no adaptive cap learning.

Identifier: `plans/implementation/routing-policy-capacity/003-capacity-caps-and-overflow.md`.

User or operator value: a provider that only tolerates a few concurrent
requests is never overrun; excess requests wait briefly and then spill to backup
providers instead of failing or stalling indefinitely.

Exit conditions:

- Concurrent requests never exceed the configured cap for any provider or
  account under a sustained loopback load.
- A queued request holds no selection claim and no selection lock, and
  cancellation removes it without leaking a permit or a waiter.
- A request that exceeds the wait budget is excluded for that attempt and
  re-selected, descending rank only after the same rank has no capacity.
- Queue depth is bounded; a full queue overflows immediately rather than
  growing.
- Reload drains waiters under the caps they admitted with, and the
  retirement-delay consequence of a long wait is documented and bounded.
- Metrics expose depth, wait distribution, and overflow counts per key; measured
  hot-path overhead is recorded in the closure evidence.

Deferred work: cross-process coordination, admission-level global queueing,
adaptive or learned caps, per-principal queue priorities beyond round robin, and
upstream request-rate and token-rate caps, which need a durable window and
measured tokens rather than a count of live work.

### Milestone 4 — M001 policy enforcement and discovery projection correction

Class: capability

Objective: make the M001 operator policy hold on every request path and in both
discovery modes after an independent audit at baseline `69247df7` found that
separate-mode discovery destructures the catalog pair in the wrong order, the
compact and selector dispatch paths construct routing facts without the policy
snapshot, and the metadata page omits a stored field.

Dependencies: no hard dependency. Corrective pass over Milestone 1; interface
on `RoutingRequestFacts`, `ModelCatalogCache::provider_model_key_pairs`,
`RoutingRouter::catalog_snapshot`, and the dashboard CSRF/admin helpers.
Operational: a loopback measurement of the added revision read for the closure
evidence Milestone 1 named.

Deliverable boundary: the pair-order fix in the discovery projection and the
admin datalists with a regression test fed by the producer's order; one
snapshot per request shared by the selector dispatch and the concrete routing
facts, including the compact path; the metadata page's input column and
effective-value source tags; the corrected audit sentence; and the acceptance
tests and guards Milestone 1 claimed but did not execute. No new policy
capability, no schema change, and no reopen of the recorded freshness
deviation or the consolidated-mode listing.

User or operator value: separate mode actually advertises provider-qualified
ids, a disabled pair is refused on every surface including remote compaction
and the selector's internal call, an operator can see and preserve every stored
metadata field, and the milestone's evidence is executable rather than
asserted.

Exit conditions:

- Separate mode lists one `model/provider` id per enabled catalog pair and
  keeps virtual aliases; the admin datalists hold the right identifiers.
- A disabled pair is never selected or dispatched on chat, streaming, compact,
  embeddings, or the selector dispatch, with `model_disabled_for_provider`.
- An unreadable store fails each inference surface closed with a typed 503.
- One snapshot is resolved per request and shared by the selector and the
  concrete request.
- The metadata page shows all four stored fields, the effective upstream value,
  and its source tag; an orphaned row says so.
- The trigger, rollback, same-`Arc`, typed-failure, `Debug`, concurrent-reader,
  reason-code, and admin-refusal evidence exists; each guard was shown failing
  on a deliberate perturbation.
- Discovery end to end for both modes, process stop/start, and the recorded
  revision-read timing are in the closure record.

Deferred work: rank and active windows (Milestone 2); capacity, queue, and
overflow (Milestone 3); freshness projection into discovery; consolidated-mode
enablement filtering.

## 8. Cross-cutting requirements

- **Storage and migration.** v69 is additive. The SQL file and the
  `checksums.json` entry land together; `rust/build.rs` fails otherwise. Prior
  migrations and their checksums are never edited. The `AGENTS.md` migration
  range is updated when v69 lands.
- **Protocol and compatibility.** No response shape changes: only the id set
  differs by mode. Every configuration key stays parseable, including
  `models.expose_mode`, which becomes documented-but-inert. `routing.strategy`
  keeps accepting only `quota_fair`. No public Rust API break; internal routing
  types may gain fields.
- **Security and auth.** All mutations require an admin principal and CSRF, and
  are rate-limited by the existing middleware. Policy rows, snapshots,
  diagnostics, and audit rows carry no credentials, prompts, or raw bodies.
- **Concurrency and cancellation.** Snapshot capture is per request. Capacity is
  acquired synchronously with the claim. Queue waits are cancellable and
  observable. Reload swaps generations without transferring queue state.
- **Observability.** The policy revision, exposure mode, and per-key queue state
  are exposed through existing status surfaces. New exclusion reasons are
  bounded and secret-free.
- **Performance.** M001 adds one indexed revision read per request on the SQLite
  gate; M003 adds a synchronous counter path. Both are measured against the
  baseline and recorded; no permanent benchmark framework is added.
- **Documentation and ops.** `architecture/deep-dive-routing.md`,
  `architecture/deep-dive-models.md`, `docs/live-config-rehash.md`,
  `AGENTS.md`, `CHANGELOG.md`, and the dashboard navigation documentation are
  updated in the milestone that changes them.

## 9. Verification strategy

Focused Rust targets per milestone, then the full serial matrix. The relevant
existing targets are `routing_domain`, `routing_claims`, `routing_fail_closed`,
`catalog_refresh`, `database_compatibility`, `build_manifest`,
`on_prem_admin_ui`, `gateway_audit`, and `dashboard_filters`. M003 adds
contention and cancellation coverage that synchronizes on an observable queue
boundary rather than fixed sleeps. Migration evidence covers an empty database
and a v68 upgrade. Restart evidence covers policy persistence. M003 closure
includes loopback load evidence for the cap and the queue.

## 10. Risks and decision points

- **Second authority.** A database overlay beside configuration can confuse
  operators. Mitigation: documented precedence, source labels in the admin
  surface, and a stop condition requiring an ADR if review classifies the
  overlay as a competing configuration authority.
- **Retirement delay.** A queued request holds its generation lease, so a long
  wait delays reload retirement. Mitigation: bounded wait budgets, documented
  consequence, and a test that a waiter drains on reload.
- **Schema rigidity.** SQLite cannot widen a CHECK constraint without a table
  rebuild. Mitigation: constrain only invariants that are certainly permanent;
  keep timezone and capability fields loosely typed.
- **Orphan rows.** Removing a provider or model from configuration leaves policy
  rows. Mitigation: tolerate and display them as orphaned; prune only through an
  explicit operator action.
- **Rank as a pin.** Rank must not become an account pin or bypass health.
  Mitigation: rank orders eligible candidates and nothing else; the selector
  contract is unchanged.
- **Admin blast radius.** A mistyped cap can strangle traffic. Mitigation:
  validation bounds, audit rows, an immediate revert path, and a visible queue
  page.
- **SQLite gate pressure.** One extra read per request is measurable.
  Mitigation: measure first; fold the revision read into an existing admission
  call if it shows up.

## 11. Completion definition

M001, M002, and M003 are closed by their own closure records; the admin surface
exposes every control named in the objectives; the capacity layer has loopback
evidence; documentation records precedence, deprecation, and the retirement
consequence; and no invariant listed in section 2 has regressed.

## 12. Milestone status

| Milestone | Status | Implementation plan | Closure record | Blockers |
|---|---|---|---|---|
| 1 | closed | [001](../implementation/routing-policy-capacity/001-policy-store-and-exposure-modes.md) | [001](../closure/routing-policy-capacity/001-status.md) | None; closed through Milestone 4. |
| 2 | blocked | — | — | Hard: no outstanding dependency — M001 is closed through Milestone 4; an implementation plan is not written yet, so the milestone is not dependency-ready. |
| 3 | ready | [003](../implementation/routing-policy-capacity/003-capacity-caps-and-overflow.md) | — | Operational: loopback evidence that the capacity layer does not meaningfully regress the hot path. |
| 4 | closed | [004](../implementation/routing-policy-capacity/004-policy-enforcement-and-projection-correction.md) | [004](../closure/routing-policy-capacity/004-status.md) | None. |
| 5 | closed | [005](../implementation/routing-policy-capacity/005-exposure-model-identity-and-projection-vocabulary-correction.md) | [005](../closure/routing-policy-capacity/005-status.md) | None; closed. |
