# Deployment Capacity Milestone 2 — One Fused Admission Read

Status: implemented

Repository baseline: `5d78693a` (branch `feat/routing-exposure-provider-family-correction`),
schema head v86. This milestone claims no migration: it reads what already
exists.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-2--one-fused-admission-read`
- `plans/subsystems/deployment-capacity-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture`

Applicable ADRs:

- None required. No reload classification, authentication semantics,
  generation/lease/fencing ownership, protocol, or public compatibility
  surface changes. `plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md`
  continues to govern what the funding-source read decides; this milestone
  changes when it is read, not what it concludes.

Primary class: infrastructure

## 1. Objective

Reduce the managed hot path from five serialized reads to two without caching
a security or authorization decision across requests: one credential
verification read, and one fused admission read that returns the access
state, the model-policy revision, the routing-policy revision, and the
funding-source facts the request already needs.

## 2. Why this milestone is ready

No hard dependency. The four reads and their owners exist and are named in
§3; the gate is a plain `Database::call`; the consumers are request-local.

One recorded decision constrains the shape: the runtime-efficiency campaign
declined to remove the per-request policy revision probe because `eggpool
users` can commit a revision while `serve` is running. This milestone keeps
that probe. It fuses the probe with its neighbours inside one gate
acquisition; it does not memoize it.

## 3. Current implementation evidence

Per managed inference request, in order:

1. `rust/src/server/middleware.rs::authenticate` calls
   `crate::identity::access_state(&state.database)`.
2. The same function calls
   `crate::identity::verify_api_token_principal(&state.database, token)`,
   which also performs a bounded `UPDATE ... last_used_at` when stale.
3. `admit_inference_body` calls `model_policy_service.snapshot(user_id)`, which
   reads `policy_state.revision` before serving a cached snapshot
   (`rust/src/model_policy.rs::snapshot`).
4. When accounting is enabled and the principal is known, the same function
   calls `predicted_funding_source`, which reads the spend preference and the
   two cached balances (`rust/src/server/middleware.rs::predicted_funding_source`).
5. `rust/src/coordinator/endpoints.rs` exposes `routing_policy_snapshot`, which
   calls `rust/src/routing_policy.rs::snapshot`; that reads
   `policy_state.revision` before serving its cached snapshot.

Publication and finalization then take the gate twice more. The gate is one
semaphore and one worker over one connection
(`rust/src/db/connection.rs::Database`), so these seven acquisitions are
serialized with every console, public-site, statistics, and maintenance read
on the instance.

## 4. Invariants that must not regress

- No decision changes. Every denial, budget hold, scope refusal, epoch
  mismatch, and policy outcome is byte-identical to baseline.
- Nothing is cached across requests. The fused value is request-local and is
  dropped with the request.
- Credential verification stays its own read with its own throttle and
  failure bookkeeping.
- Each owning module keeps its SQL. The fusion composes owner-provided
  connection-level functions; it does not move `policy_state` or
  `user_access_state` knowledge into a new authority.
- The per-request policy revision probe stays, for the reason recorded by
  runtime-efficiency M004.
- Failure stays fail-closed with the existing response shapes
  (`auth_unavailable`, `policy_snapshot_error_response`).

## 5. Scope

### In scope

- Connection-level read helpers in `identity`, `model_policy`,
  `routing_policy`, and the billing/spend read.
- One composer that runs them inside one `Database::call`.
- One request-extension carrier so consumers read the fused value instead of
  calling their own snapshot.
- A bounded read counter for tests and for the qualification diagnostic.

### Explicitly out of scope

- Caching credential verification, access state, or policy across requests.
- Removing any revision probe.
- Changing publication or finalization transactions.
- Changing the gate, WAL mode, worker count, or connection count.
- A second connection (M005).

## 6. Required production changes

**Connection-level read helpers.** In `rust/src/identity.rs`,
`rust/src/model_policy.rs`, `rust/src/routing_policy.rs`, and the billing
module that answers the funding-source read, split the existing body into a
`fn ..._with(connection: &Connection) -> Result<...>` plus the existing async
wrapper that calls it inside one `Database::call`. No SQL changes and no new
queries; the wrappers keep their present signatures and behavior.

**Fused admission read.** A new module under `rust/src/request/` (for example
`rust/src/request/admission_facts.rs`) exposing
`AdmissionFacts::read(database, user_id: Option<&str>, accounting: bool) ->
Result<AdmissionFacts, AdmissionFactsError>` that performs one
`Database::call` and, inside it, calls the four connection-level helpers.
`AdmissionFacts` is an owned, bounded value: access state, model-policy
snapshot revision plus its cached snapshot handle, routing-policy snapshot
handle, and the optional funding-source facts. It carries no credential and
no raw body.

**Wiring.** `authenticate` fills request extensions with `AdmissionFacts`
after credential verification; `admit_inference_body` reads the model-policy
and funding-source facts from it; `execute_endpoint` reads the routing-policy
snapshot from it. Each consumer keeps its own error mapping so a failure
still produces the same response as today.

**Bounded observation.** `Database` gains a per-kind acquisition counter
behind the existing `test-support` feature, and the non-default
`qualification-db-diagnostics` collector gains
`TransactionKind::AdmissionRead` so the physical runner can corroborate the
count end to end.

## 7. Ordered work packages

### Work package A — Connection-level helpers

Intent: make each owner's read composable without moving its authority.

Required changes: the four `*_with` functions and their wrappers.

Acceptance evidence: existing unit tests pass unchanged; a test asserts each
wrapper still issues exactly its own read and no more.

### Work package B — The fused read and its carrier

Intent: one gate acquisition for the admission facts.

Required changes: `AdmissionFacts`, its error type, and one `call` that
composes the helpers in a fixed order.

Acceptance evidence: a test with a populated database asserts one acquired
permit for the fused read regardless of which optional facts are requested; a
missing row yields the same error the individual read yields today.

### Work package C — Consumer wiring

Intent: consumers stop issuing their own reads.

Required changes: middleware, `admit_inference_body`, and `execute_endpoint`
read from the carrier.

Acceptance evidence: outcome-equivalence tests for every denial path
(revoked credential, scope refusal, epoch mismatch, budget refusal, missing
policy) produce the same status and body as baseline; a test that commits a
policy revision between two requests observes the new revision on the second
request.

### Work package D — Read-count observation

Intent: the reduction is measurable without a profiler.

Required changes: the `test-support` counter and
`TransactionKind::AdmissionRead`.

Acceptance evidence: a router-level test drives one managed request over
`/v1/chat/completions` and asserts exactly one admission read and exactly one
credential read before publication.

## 8. Failure, cancellation, restart, contention semantics

The fused read is read-only and takes no explicit transaction; the single
worker serializes it, so the four sub-reads observe one point in time with no
interleaving from another connection in this process. A second process (the
CLI) can still commit between statements exactly as it can today, which is
why no revision is cached. An error in any sub-read fails the request closed
through the consumer's existing mapping. A caller that disconnects before the
read completes drops the future; the fenced closure finishes without writing
anything. A reload during the read publishes a new generation without
affecting the value the request already holds.

## 9. Compatibility and migration

No migration, no configuration leaf, no protocol change, no endpoint change.
Public `FiniteRequest` and `CompactAdmittedRequest` shapes are untouched.
`AdmissionFacts` is crate-internal.

## 10. Required tests

- `rust/src/request/admission_facts.rs` unit tests: composition order, one
  permit, optional branches, error propagation.
- `rust/tests/coordinator_publication.rs` or an adjacent target: outcome
  equivalence for the denial paths (status and body).
- A router-level target (pattern: `rust/tests/dashboard_public_model_page.rs`)
  for the read-count assertion and the revision-observed-on-next-request
  assertion.
- `rust/src/db/connection.rs` unit tests for the counter and the new
  transaction kind.

Serial execution (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
uv run ruff check scripts/ tests/tooling/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- `architecture/deep-dive-request-lifecycle.md`: the admission-read step names
  one fused acquisition and the credential read that stays separate.
- `architecture/deep-dive-database.md`: the gate section states what a request
  reads and that no fact is cached across requests.
- `AGENTS.md`: only if the module map gains a file.

## 13. Acceptance criteria

- A managed inference request performs one admission read and one credential
  read before publication.
- Every denial, budget, and policy outcome is identical to baseline.
- A policy revision committed between two requests is observed by the second
  request.
- No value survives the request that read it.
- No module gains a second copy of another module's SQL.

## 14. Stop conditions

Stop and report when: fusion requires caching an authorization fact across
requests; a consumer cannot be wired without changing a response shape; the
composed read would need an explicit transaction to stay consistent (that is
a different design and needs review); the change would move budget or policy
ownership; or the work expands into publication/finalization transactions.

## 15. Closure evidence required

The closure record must contain: implementation commits; the read-count
evidence at both the test seam and (if available) the qualification feature;
the outcome-equivalence matrix; the revision-observed test; commands run with
results; and the statement that no caching was introduced.

## 16. Handoff notes

- The gate is one semaphore over one worker: keep the fused closure short and
  free of formatting, logging, or allocation-heavy work.
- Do not add a second `Database::call` inside the composer; that defeats the
  milestone.
- `qualification-db-diagnostics` is non-default; the default build must not
  depend on it.
- Rust tests are serial.
