# Deep Dive: Routing and Quota

Back to [Architecture](README.md)

See also the review index in [overview.md](overview.md) (§8).

## Ownership

`rust/src/routing/` owns deterministic provider/account selection. `rust/src/quota/` owns
windowed quota state and fair-share scoring. Authority files are `rust/src/routing/mod.rs`,
`router.rs`, `eligibility.rs`, `fairness.rs`, `claim.rs` and `rust/src/quota/mod.rs`,
`state.rs`, `estimator.rs`, `scorer.rs`.

`RoutingRouter` (`router.rs`) holds one generation of in-memory routing state: `AccountRegistry`,
shared `ModelCatalogCache`, `QuotaEstimator`, `HealthManager`, `ModelQuarantine`,
`DurableHealth`, `EligibilityPolicy`, the claim book, `FairnessRotor`, and one async
selection lock. Construction is `new` or `with_shared_catalog`; the catalog lock is shared
with `CatalogService` so refreshes become visible to routing atomically. `with_quarantine`,
`with_durable_health`, `with_random_source`, `with_missing_account_recovery`, and
`with_recovery_clock` attach optional collaborators without changing the selection
contract.

The health manager is not optional in the production generation: the build path always
supplies one, and the router treats an absent manager as fail-closed rather than as
"nothing to check". An account whose health cannot be evaluated is not treated as healthy,
so a router built without a manager selects nothing. The quarantine and the durable health
repositories are attached by the generation build path, which hydrates them from the
persisted rows before the generation is published.

Semantic model choice happens before this module: the neutral `eggpool-model-routing` crate
validates/compiles policy and `rust/src/model_router.rs` owns the Tokio affinity cache. A
selector resolves a virtual model to one concrete model; it cannot pin an account, bypass
health/quota, or reselect after submission.

Downstream per-user model authorization is a separate earlier gate in
`coordinator/endpoints.rs`. One immutable `ModelPolicySnapshot` is resolved for
the authenticated user and checks the requested ID, the virtual alias, the
selector model, and the resolved concrete route before ordinary account
selection. Exact `model/provider` rules are supported; instance denials win
over user overrides, which win over profile rules and defaults. An affinity
hit and selector repair use the same request snapshot. A policy denial returns
403 before the concrete provider attempt, while provider eligibility,
health, quota, and fairness remain owned by this routing module.

Profile rate ceilings are downstream admission controls, not inputs to RoutingRouter. Publication intersects the profile concurrency ceiling with the matching member rule and instance ceiling; the requests-per-minute bucket also intersects the configured per-principal rate, while the requested-tokens-per-second bucket charges the conservative worst-case proof. The rate buckets are process-local and reset on restart. Refusals do not change routing score, provider health, or account backoff.

## Operator routing policy

An operator policy overlay sits beside configuration, not inside it.
`rust/src/routing_policy.rs` owns a process-wide `RoutingPolicyService`, and
`rust/src/db/routing_policy.rs` owns the durable rows introduced by migration
v69. A policy row is an explicit override; absence means inherit the
configuration baseline and then the upstream catalog fact, so reverting is a
row delete rather than a sentinel value.

Precedence is policy row, then configuration, then the upstream catalog entry.
The overlay carries the exposure mode, per-provider-model enablement,
metadata overrides, and the v90 capacity overrides. It has no rank or window
column: those remain with the blocked M002 plan.

Every mutating table carries insert, update, and delete triggers that advance a
singleton revision. Admission calls `RoutingPolicyService::snapshot()`, which
performs one indexed revision read and returns a cached immutable snapshot when
it matches; otherwise it rebuilds the snapshot in one transaction. The request
carries that snapshot as `RoutingRequestFacts::routing_policy`, so selection
reads policy without I/O and an edit can never change decisions already made.
Admission resolves the snapshot once per request and shares that `Arc` with the
selector's internal dispatch and the concrete routing facts, so a virtual-model
request cannot observe two different policies; the compact and embeddings
surfaces capture it on the same terms. An unreadable store fails every
inference surface closed with the typed `RoutingPolicyUnavailable` outcome
instead of silently ignoring a configured disable.

`candidate_for_account` checks an explicit provider-model disable immediately
after the credentials and provider gates, before health, quarantine, catalog,
and freshness work, and reports `model_disabled_for_provider`. Discovery
projects the same snapshot: consolidated mode lists canonical ids, separate
mode lists one `model/provider` id per enabled provider-model pair and keeps
virtual aliases unqualified. The compatibility key `models.expose_mode` accepts `union`,
`intersection`, and `healthy_union` (default `union`) and is classified
as live-reloadable, but it has no runtime consumer; it is inert since migration
v69. The live database `ExposureMode` vocabulary is exactly `consolidated`
and `separate`; only that stored mode controls exposure through the admin
`/routing/policy` page.

The admin surface is `/routing/policy` with admin-scoped, CSRF-protected
`/admin/routing/*` mutations. Each committed mutation writes exactly one
`routing_policy_audit` row in the same transaction. Only a refused mutation, or
a revert of a row that does not exist, writes nothing; saving an unchanged
value is an ordinary committed mutation, so it is audited and advances the
revision. The metadata table shows every stored field beside the effective
upstream value and the source tag that value came from, and reports a row the
catalog does not know as `orphaned` rather than inventing a fact.

## Capacity caps and overflow

`rust/src/db/routing_policy.rs` owns the v90 `capacity_policy` rows, added by
`0090_capacity_policy.sql` with PostgreSQL pairing `091_capacity_policy.sql`.
A row is keyed by one of three kinds — `provider`, `provider_model`, or
`account` — with the target columns constrained by the kind, `max_concurrent`
bounded 0–100000, `queue_depth` bounded 0–1024, `wait_budget_ms` bounded
0–60000, and `enabled`. Insert, update, and delete triggers advance the same
`routing_policy_state` revision the rest of the overlay uses, so a cap edit
invalidates the cached request snapshot exactly like any other policy edit.
Absence means uncapped; a disabled row or `max_concurrent = 0` contributes no
permit; a more specific key never widens a broader one.

`RoutingPolicySnapshot::capacity_permits(provider, model, account)` resolves
every applicable key for one candidate in canonical order `provider` <
`provider_model` < `account`. Every applicable key intersects: a candidate
must acquire all of them or none.

`rust/src/routing/capacity.rs` owns the process-owned `CapacityRegistry`,
constructed once on `ProcessRuntime` and attached to the router, so every
generation handle shares the same active counts, FIFO queues, and metrics.
Acquire is synchronous and non-blocking inside the existing selection lock:
for one candidate it either returns a `CapacityLease` holding every key, a
`CapacityWait` naming the blocked key and the minimum wait budget across the
keys, or an immediate `CapacityOverflow { key, queue_full }` when a key has
zero budget, zero queue depth, or a full queue. A request that queues or
overflows acquires no permit and no claim. The waiter is returned to the
coordinator and awaited outside the selection lock and outside any claim;
promotion reserves the active counts before notifying it, so a timed-out or
cancelled waiter releases only its own grant and leaves no queue entry.
Release is idempotent — an atomic flag with a drop backstop — and rides the
claim lifecycle: `rollback_claim`, `release_active_claim`, and `release_all`
release the lease, while `convert_claim_after_durable_publication` keeps it
until finalization releases it.

`rust/src/coordinator/finite.rs` and
`rust/src/coordinator/streaming/coordinator.rs` handle
`SelectionOutcome::Queued(wait)` by calling
`RoutingRouter::resolve_capacity_wait` and reselecting with the excluded
account; a wait timeout returns the same exclusion. A granted wait calls
`select_and_claim_for_account_with_capacity` for the granted account without
taking a second permit. Priority tiers are tried highest first: within one
tier a retained wait is returned before descending, a later same-tier
admission cancels the earlier wait, and only overflow exclusions
(`capacity_exhausted`, `capacity_queue_full`) let the loop continue within
the tier and descend after that tier has no capacity.

The operator surface is one capacity section on `/routing/policy`, with
`/admin/routing/capacity` and `/admin/routing/capacity/remove` mutations that
are admin-scoped, CSRF-protected, and audited like the rest of the overlay.
Each row shows the upstream fact (provider in catalog, pair in catalog,
account registered) and its state (`Enabled`, `Disabled`, or `Disabled (zero
cap)`). `ProxyStatusSnapshot::capacity` and `eggpool runtime-status --json`
report bounded `CapacityStatusSummary` entries (at most 256 keys): key kind
and canonical key, active, `max_observed`, queued, wait buckets (≤10 ms,
≤100 ms, ≤1 s, >1 s), and overflow count. These remain the process-local M003
registry view. In multi mode, after local admission and the probe check,
`RoutingRouter::select_and_claim_with_preference` acquires a shared set through
`SharedCoordination`, before shared hard-quota reservation and upstream
submission. The typed operation in `rust/src/db/domains/coordination.rs`
locks keys canonically and counts only unexpired permits joined to the live
v88 node lease (`p.node_epoch = l.fencing_epoch`). A full shared cap releases
the local lease and reuses `capacity_exhausted`/reselect; a store or lease
error fails closed with the existing coordination error. Permit sets renew
every 10 seconds against a 30-second database-time expiry, with bounded stale
row cleanup and best-effort release. A lost lease fences new attempts while
an admitted stream may drain under the bounded-overlap behavior. Single mode
and SQLite retain the in-memory registry and issue no shared capacity SQL;
there is no shared queue or adaptive cap learning.

## Eligibility gates

`eligibility.rs::build_eligible_candidates` is the read-only gate. `EligibilityPolicy::from_config`
derives it from `RoutingConfig` (`local_quota_mode`, `fairness_mode`, `fairness_epsilon`,
`fairness_scope`, `near_tie_epsilon`) plus `TranscoderPolicy` (`prefer_native`,
`capability_policy`). Concrete request resolution uses
`RoutingRouter::resolve_model_reference`: an exact catalog id wins over an
optional `provider/model` suffix, and otherwise `ModelCatalogCache::parse_model_provider`
splits the final-slash qualifier into a provider pin. Production admission
stores that resolved canonical id and pin in `RoutingRequestFacts`;
`RoutingRequestFacts::from_model_id` remains a compatibility constructor using
the same qualifier parser.

Before that per-account scoring, a generation snapshot of personal upstream
bindings drops an account that is withdrawn, ambiguously owned, or bound to
someone other than the request principal (`personal_upstream`). Grant and
binding persistence lives in `db/domains/personal_upstream.rs`;
`rust/src/personal_upstream.rs` retains validation, authorization decisions,
config/env file mutation, and publish/rollback sequencing. File mutation
remains node-local until public-production M007, and binding rows never store
provider secrets. The retired per-account redistribution attestation is not an eligibility predicate: an enabled account is offered under its real gates, and upstream terms compliance
is the operator's responsibility. A missing
binding leaves the account shared. The legacy shared-key principal has no user
id and cannot select a bound account.

Per account, `candidate_for_account` checks, in order: enabled, usable credentials,
requested provider (`no_provider` when the account has no provider vs `wrong_provider`),
request surface (`RequestSurface`), requested/transcodable protocol,
read-only health (`is_model_healthy_read_only`), exact quarantine keys (exact upstream plus
canonical-only, `unknown` protocol partition for missing protocol), catalog support,
freshness (`account_model_is_fresh`), thinking capability policy, and `LocalQuotaMode::HardCap`
(`AccountQuota::is_within_limits`). Failures emit bounded `RoutingExclusion` reason codes
(`disabled`, `auth_failed`, `no_provider`/`wrong_provider`, `no_surface`, `no_protocol`,
`circuit_open`, `cooldown`, `rate_limited`, `quota_exhausted` (health-gate when the health
snapshot reports `quota_exhausted`, distinct from the `HardCap` estimator gate below),
`model_quarantined`, `no_model`, `model_stale`, `thinking_unsupported`, `thinking_unknown`,
`thinking_conflicting`, `thinking_toggle_unsupported`/`thinking_toggle_unknown`,
`thinking_effort_unsupported`/`thinking_effort_unknown`,
`thinking_budget_unsupported`/`thinking_budget_unknown`, `protocol_mismatch`,
`malformed_score`). `probe_unavailable` is not an eligibility code:
`router.rs::select_and_claim_with_preference` adds it after eligibility when
`try_acquire_request` loses the half-open probe race. Request-provided capability policy
overrides configured policy only when non-empty; scoring collections stay `BTreeMap`-ordered.

Two gates fail closed rather than open. The `LocalQuotaMode::HardCap` gate requires a
quota record: an account with no record cannot be shown to be within its limits, so it is
excluded with the same `quota_exhausted` reason code as a record that is over its limits.
`LocalQuotaMode::ScoreOnly` does not admit on quota grounds and is unaffected. The
read-only health probe requires a health manager for the same reason: an absent manager is
not the same fact as a manager reporting a healthy account.

A quota observation with a non-finite timestamp is rejected before any counter moves.
Such a timestamp cannot be ordered against the window's other observations and could never
be pruned, so admitting it would inflate the window permanently.

## Scoring (load-based, never cost-based)

`QuotaFairScorer` (`scorer.rs`) is pure: it snapshots estimator state once and never does
SQLite/network I/O. `RoutingScore::final_score` is `quota_score + inflight_penalty +
health_penalty` (`INFINITY` when ineligible). Policy constants are `ScoringPolicy`
(`mean_weight`, `inflight_penalty_per_request`, `health_penalty_value`, `near_tie_epsilon`,
`prefer_native`).

The router hot path uses the ordered pair `QuotaEstimator::snapshot_ordered` plus
`QuotaFairScorer::score_ordered`: borrowed caller-ordered names, one estimator lock, one
request-wide `projected_tokens` scalar, hard-zeroed health penalty (`scorer.rs:141` passes
`0.0`; `eligibility.rs:248-258` wires the ordered path), scores aligned by index with the
eligible `Vec<RoutingCandidate>`. Health acts via the read-only gate and breaker/probe, not
via score; the public `score_accounts` is the only path honoring `health_penalties`.
Missing accounts score exactly like the public `score_accounts` empty case. `rank_accounts`
sorts only `final_score` → `prefer_native` → name with no tier, so it is not order-equivalent
to the router sort; `near_ties` remains available. `AccountQuota::utilization` blends
5h/weekly/monthly request/token pressure. The router patches `score.tier` and
`requires_transcode` post-score (`eligibility.rs:276-278`) then sorts priority tier DESC →
`final_score` ASC → `prefer_native` → account name; higher `routing_priority` always beats
load, and fairness applies only inside one priority band.

`QuotaEstimator` (`estimator.rs`) mirrors durable usage plus local ownership:
`add_pending_claim`, `release_pending_claim`, `convert_pending_claim`, `add_reservation`,
`remove_reservation`, `record_usage`, `hydrate_usage_windows`, `estimate_cost`,
`configure_policy`, `get_account_quota`. Estimates use per-account/model EWMA, then global
EWMA, then configured overrides, then family fallback, then a bounded global fallback; costs
are reservation sizing only and never steer selection toward cheaper providers.

## Fairness

`fairness.rs` partitions a `FairnessRotor` by `FairnessKey` (`provider_id`, `model_id`,
`protocol`, `priority`, `client_protocol`; `FairnessKey::to_key_string` renders it).
`FairnessMode` is `Off`, `RoundRobin`, or `Random`; `FairnessScope` is
`ProviderModelProtocol`, `ProviderModel`, or `PriorityModelProtocol`. Only the top-priority
near-tied band (within `fairness_epsilon`, defaulting to `near_tie_epsilon`) rotates; the
band also splits on `requires_transcode` when `prefer_native` is set. `Off` or fewer than 2
band members emits `FairnessDecision::not_applied` (`disabled`/`not_tied`). `RoundRobin`
rotates via the rotor (`order_named` preview, `commit` only after a claim owns all local
state); `Random` picks via `FairnessRandom::choose_index`, while preview (`apply=false`)
returns identity order with `applied=false`/`reason="preview"`. `build_routing_plan` and
`has_eligible_pairing` always preview, so they never advance the rotor or consume randomness.
Keys are LRU-bounded by `FAIRNESS_KEY_HARD_CAP`
(4,096); randomness is injected via `FairnessRandom::choose_index`
(`DeterministicFairnessRandom` by default). `FairnessDecision` records mode, application,
key, scope, width, anchor score, and ordered accounts for secret-free traces.

## Selection claim transaction

`select_and_claim_with_preference` (via `select_and_claim` and the alternate-wire-only
`select_and_claim_for_account`) holds `selection_lock` (one async mutex) across local
snapshot, candidate, probe, fairness, and claim-publication work. In single mode and
multi-mode `score_only`, the post-lock selection path is synchronous. In multi mode
with `local_quota_mode = "hard_cap"`, it also awaits the shared PostgreSQL quota
reservation before `add_pending_claim` and `claim::publish`; this is the intentional
coordination I/O exception, not a provider call.

`SelectionClaim` (`claim.rs`) is an explicit token with no `Drop` side effects. Terminal
paths are `rollback_claim`, `convert_claim_after_durable_publication`,
`release_active_claim`, `release_quota_reservation`, and combined `release_all`.
`SelectionSnapshot` (`RoutingDecisionTrace`) carries only bounded routing metadata for
durable publication via `trace_for`; request bodies, credentials, and provider error text
never enter it. `publish` fails closed on a poisoned claim book (`ClaimError::Poisoned`);
duplicate finalization returns `ClaimTransition::AlreadyTransitioned` instead of double
subtracting. A pending reservation and its half-open probe are acquired before `publish`,
so a refused publication compensates both before returning. The active-count decrement is
checked before the estimator is mutated under the same book lock, so a claim can never be
left `Pending` after a failed release. `record_success` and `apply_failure_effects` apply only the narrow typed
health transitions owned at that boundary; model-scoped failures never advance the account
circuit. `apply_failure_effects` runs on the failure path, after the claim has been
published, so the durable mirror it writes never happens inside the selection critical
section. It records the decision the live path applied rather than a recomputed one.

The backoff duration that effect applies is policy-derived, never an inline constant.
`apply_failure_effects` resolves the typed `BackoffReason` the classifier produced, reads
the escalation rung the health manager already tracks for that account (or, for a
model-scoped reason, for that model), and asks `health::compute_backoff_seconds` for the
bounded delay. The classifier's duration is the policy's retry-after hint input: for the
reasons whose policy consumes a provider hint it is the upstream hint, and for every other
reason the policy ignores it and derives the duration from its own base delay and rung. The
result never exceeds the cap the reason's policy declares, and a reason whose policy has no
timed backoff produces none. The escalation state is therefore the health manager's
existing counters, never a second map inside this module, and no await is added to the
selection lock.

The durable account-scoped mirror follows the same policy. A reason with a timed backoff is
persisted with the deadline the live path applied. The authentication failure is the one
shape without a deadline: its policy declares no delay, so the live effect is the account
disable and the durable row is written on the `(account_id, NULL, 'authentication_failed')`
key with no expiry, which the hydration restores as a disable that has no deadline. The
in-memory disable and its timing are unchanged; the durable row only makes the suppression
survive a restart, and the credential-change path releases it.

`with_missing_account_recovery` rejects a non-finite or non-positive interval instead of
coercing it: `f64::max` ignores NaN, so a NaN interval silently became "no interval at
all" and let every request re-probe a missing account immediately. A rejected value leaves
the previously configured interval in place. Both recovery readers take the effective
interval from one helper, so the attempt-retention window and the attempt-allowance
check cannot disagree about the same configured value.

User budgets are enforced later at the durable publication boundary, after the
principal and concrete model are bound. `coordinator/publication.rs` checks
every matching aggregate and exact-model UTC day/month rule and inserts a
SQLite hold atomically with the request, attempt, and provider reservation.
This is independent from account quota scoring and does not change the
load-based selection order. Token holds use a bounded request-size estimate;
microdollar holds use the existing estimated cost projection, including its
fallback. They are not exact output-token or invoice caps.

Member profile rate ceilings are admission gates, not routing inputs. The
profile concurrency ceiling is checked with matching user and instance
concurrency ceilings in the existing `coordinator/publication.rs` transaction;
a refusal rolls back before a request row or provider attempt is written and
does not affect account health or backoff. The requests-per-minute ceiling narrows the same `admission_fairness` policy
before body collection, while requested tokens per second uses the token-rate
admission port at publication, charged against the conservative token proof
used by the budget hold. In single mode both buckets are process-local and
reset on restart; in multi mode their state is shared in PostgreSQL across
nodes. Neither rate enters candidate scoring or changes account health/backoff. None of
these member-level gates enters candidate scoring or changes account health or
backoff. They provide no per-model downstream tier; upstream provider capacity
is a separate, process-owned layer (`routing-policy-capacity M003`) that
admits or overflows an actual provider attempt and is not a rate ceiling.

## Shared hard quota in multi mode

When `local_quota_mode = "hard_cap"`, the multi-mode router reserves durable
account quota through `SharedCoordination::try_reserve_quota` before publishing
the local `SelectionClaim`. The short PostgreSQL transaction reads completed
request usage and active reservations for live node epochs under an
account-scoped advisory lock, then evaluates the same `AccountQuota` policy
used by local routing; there is no second quota policy. `score_only` continues
to use quota for advisory scoring and does not acquire this shared hard-cap
reservation.

If the policy cannot be loaded or the reservation is refused, the router
releases the half-open probe and excludes the account as `quota_exhausted`.
A coordination/database error releases the probe and returns
`ClaimError::CoordinationUnavailable`; it never falls back to a local hard-cap
decision. A later claim-publication failure compensates both the pending local
claim and the shared reservation, and terminal/cancellation paths release the
shared reservation through the claim lifecycle.

## Invariants

- Selection is deterministic and load-based; pricing/accounting never influences ranking.
- Selectors resolve models only; they cannot pin accounts, bypass health/quota, or reselect
  after submission.
- Quarantine, backoff, capability, and freshness gates run before scoring and stay scoped to
  the provider/model facts that produced them.
- Every claim is released exactly once per ownership bit on all terminal paths.
- Read-only plan/readiness paths never advance the fairness rotor or acquire probes.
- Failures fail closed (poisoned locks, unknown accounts, underflow) without silently
  clamping ownership counters.
- The live backoff duration is the reason's policy, bounded by that policy's cap, and the
  escalation rung is the health manager's existing per-account and per-model counter.
- A durable health mirror never widens the live window: the persisted expiry is the
  deadline the live path applied, and a terminal withdrawal is never persisted as a
  terminal row.
- A durable account-scoped row is unique per `(account_id, reason)`, and the credential
  rejection is persisted in the deadline-less shape the validator accepts.

## Verification

```bash
cargo test --manifest-path rust/Cargo.toml --test routing_domain -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_claims -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_capacity -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy_enforcement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test backoff_policy_adoption -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test quota -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test model_router -- --test-threads=1
```
