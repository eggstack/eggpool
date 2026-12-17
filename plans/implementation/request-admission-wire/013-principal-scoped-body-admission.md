# Request Admission and Wire Milestone 013 — Principal-scoped raw-body admission

Status: implemented

Repository baseline: `5fd49b5b`

Source roadmap:

- plans/subsystems/request-admission-wire-roadmap.md#milestone-013--principal-scoped-raw-body-admission

Long-term requirements:

- plans/000-long-term-specification.md (bounded generation-owned request admission, thin HTTP adapters, secret-free resource handling)
- plans/001-terminology-and-domain-model.md (generation, lease, admission, and request-lifecycle ownership)
- plans/000-long-term-specification.md#5-performance-posture (the raw-byte bound is a resource invariant, not a second configuration authority)

Applicable ADRs:

- None required. This milestone changes only process-local raw-body accounting. It does not change EggServe's transport/concurrency limits or Tokio runtime, so ADR-0039 is not a dependency.

Primary class: invariant

## 1. Objective

For an explicitly declared public capacity posture, bound retained raw inference bytes both process-wide and per authenticated user, attribute internal selector-body copies to the originating user, and report which bound refused admission. Keep the existing request-body limit generation-owned and live.

This is isolation, not a guarantee that another request is admitted whenever a principal is refused: the process-wide ceiling remains authoritative and can refuse every caller when it is full. No queue, starvation guarantee, exact-RSS guarantee, or throughput promise is added.

## 2. Why this milestone is ready

No hard dependency is outstanding. Request-admission-wire M001 is closed; its process-local RAII budget, real-socket tests, and generation-owned live-limit behavior are recorded in plans/closure/request-admission-wire/001-status.md. The capacity resolver and generation projection are implemented and closed by deployment-capacity M001 (plans/closure/deployment-capacity/001-status.md). The request path already has an authenticated user ID and a bounded principal-state setting; the selector receives RequestAttribution with the same user ID.

The interface facts needed here are stable: RuntimeGeneration carries ResolvedCapacity; deployment.capacity is restart-required; server.max_request_body_bytes is live-reloadable; old GenerationLeases remain on their acquired generation. The change needs no new configuration leaf, protocol, schema, or storage. It does not depend on the downstream-concurrency decision or diagnostics milestone.

## 3. Current implementation evidence

- rust/src/request/resource_budget.rs has one process-global AtomicUsize and overflow-safe compare/exchange for acquire, grow, and RAII release. Its effective ceiling is max(64 MiB, the request's live limit), capped at 256 MiB. It has no principal accounting.
- rust/src/server/middleware.rs::admit_inference_body acquires the generation lease before collection, reads that generation's server.max_request_body_bytes, resolves the authenticated user ID, reserves a small initial amount, and grows accounting per frame. The configured request limit may be as large as 1 GiB, so the 256 MiB raw-body ceiling can refuse a body below the configured request limit.
- rust/src/request/admission_fairness.rs keys rate buckets by user ID (or one legacy/unattributed key), bounds tracked keys using admission_fairness.max_tracked_principals, and performs bounded cleanup. It accounts requests per time window, not bytes; it is not a byte-budget substitute.
- rust/src/coordinator/semantic.rs::execute_selector serializes an additional internal body and reserves it against the process counter with the fixed MAX_RAW_BODY_BUDGET_BYTES value. It does not use the originating principal or the active generation's body-budget policy. The internal parse also uses AdmissionOptions::default().max_body_bytes.
- rust/src/server/inference.rs keeps the ingress reservation through handler execution. The downstream streaming body task keeps the GenerationLease, not the raw-body reservation. The existing server_transport test unknown_body_reservation_releases_at_stream_handoff covers a response stream that remains open after the handler hands it off; the raw-byte guard is not meant to track response-stream lifetime after the request body is no longer retained.
- rust/src/config_reload_policy.rs classifies server.max_request_body_bytes as Live and deployment.capacity as RestartRequired. A live body-limit update affects newly leased generations; an already admitted request continues with the limit/policy it captured. Existing aggregate reservations remain counted until released.
- Raw-body backpressure currently returns 429 and Retry-After: 1 with a generic detail. x-eggpool-admission-scope already describes request-rate scopes, but raw-body refusal does not identify whether the global or per-user byte bound was reached.

## 4. Invariants that must not regress

- Every inference route acquires one GenerationLease before application body collection and enforces that generation's server.max_request_body_bytes before coordinator execution.
- The request-body limit remains a maximum accepted body size, not a promise that a request of that size fits an independent process or principal memory budget.
- A hard process-wide retained-raw-byte ceiling remains. For declared public capacity, use the code-owned 512 MiB ceiling; the public per-user ceiling is one eighth of it (64 MiB). These are proposed code-owned design choices for implementation review, not values justified by a representative-memory measurement, a measured serving envelope, or an RSS bound.
- Only ResolvedCapacity::is_declared_public() enables the new public raw-body policy. Explicit local and inherited capacity keep the existing formula exactly: min(max(64 MiB, leased live limit), 256 MiB), with no per-user byte cap. Inherited public capacity remains inherited and does not count as explicitly declared public.
- For declared public capacity, a principal may not consume more than its 64 MiB byte share, including any simultaneously retained selector body. The global ceiling can still be exhausted by multiple principals; a global refusal is valid even when the refusing principal is below its share.
- Use the authenticated user ID as the key, not credential/session ID, so that one user's credentials share a budget. Requests without a user ID share one stable Unattributed key; they must not bypass per-user accounting by omitting identity. Do not log or expose principal keys.
- The number of active principal keys is bounded by the already validated admission_fairness.max_tracked_principals value for the captured generation (default 4096, validated maximum 65536). Do not add a separate setting. Only nonzero active reservations occupy a key. Remove the entry when its final byte reservation is released; never evict an active key to admit another principal. If the key cap is full, refuse the new key explicitly rather than falling back to global-only accounting. Across live changes to the setting, compare the current active-key count to the incoming request’s captured cap; retain old active entries until their final release and refuse new keys until the applicable cap permits them.
- The global total and per-principal totals change as one accounting operation on acquire, growth, and release. No CAS-then-map-update or map-then-CAS sequence may expose a partially charged reservation. A short process-local lock around the bounded state is acceptable; never hold it across await, body polling, coordinator work, or I/O. Do not claim the implementation is lock-free.
- Middleware and internal selector reservations use the same process state and the same immutable per-request policy/key. For declared public, selector reserialization is charged as additional retained bytes to the originating user and the fixed 256 MiB selector-only ceiling is replaced. Local/inherit keep the existing selector ceiling.
- A reservation follows the bytes it accounts for, not the downstream response stream. In the current path it is released at handler/stream handoff when no request-body owner remains. If a future owner retains those bytes beyond handoff, that owner must retain the guard too. A GenerationLease may outlive the handler in the stream task; that does not imply that the raw-body reservation does.
- Release is exact once when the last guard owner drops, including early rejection, successful finite completion, cancellation, disconnect, and unwinding. Restart resets process-local counters. No body, prompt, credential, or principal identifier enters persistence or diagnostics.
- Resource refusal remains 429 with Retry-After. Global-byte, per-principal-byte, and principal-key-capacity refusals are distinguishable from each other and from request-rate limiting without publishing counts or identities.

## 5. Scope

### In scope

- A code-owned 512 MiB aggregate ceiling and one-eighth per-user ceiling for explicitly declared public capacity.
- One bounded, atomically updated ledger for aggregate bytes and active per-user bytes, with cleanup on final release.
- A request-scoped immutable budget context propagated from middleware through the coordinator to the internal selector dispatch.
- Distinct global-byte, per-user-byte, and principal-key-capacity refusal scopes.
- Focused unit, selector, real-socket contention, live-generation, cancellation, and stream-handoff tests.
- Documentation of the independent request-size and raw-byte limits.

### Explicitly out of scope

- EggServe's 1 GiB transport ceiling, 1024 connection/request ceilings, runtime flavor, provider fan-in, SQLite gate, or any ADR-0039 decision.
- A guarantee that a request at server.max_request_body_bytes is admitted. The resource share may be lower than that configured maximum and the aggregate budget may be occupied.
- A guarantee that a different principal is admitted when the global ceiling is full; queueing, waiting, fairness scheduling, and overflow are out of scope.
- A streaming JSON parser, temporary-file/spool path, mmap, provider-body streaming redesign, or exact process-RSS accounting.
- New configuration, persisted state, schema/migration, rate policy, authentication semantics, request/wire semantics, model routing, retry policy, or response-stream changes.
- Changes to public FiniteRequest or CompactAdmittedRequest shapes.

## 6. Required production changes

**Policy resolution.** Resolve one immutable body-budget policy before reading the body from the acquired generation: declared-public status, aggregate ceiling, per-user ceiling, live request limit for diagnostics/validation ordering, and active-key bound. Explicitly declared public uses 512 MiB aggregate and 64 MiB per user. Local and inherit preserve the existing effective-ceiling formula and do not allocate principal keys. Do not raise the per-user share to the live request limit; the request limit is an upper bound and the independent byte budget may refuse earlier.

**Atomic bounded accounting.** Replace the global-only counter with a process-local BudgetState guarded by one short mutex. It holds total bytes and a bounded map from PrincipalKey (User(user_id) or Unattributed) to bytes. Acquire/grow checks global, key-capacity, and principal limits and commits both totals together. Return a typed refusal reason. Release decrements both totals together, removes the principal entry at zero, and is driven by the RAII guard's final drop. Check arithmetic; do not saturate into a false successful reservation.

**Request context and selector.** Build a private request-scoped budget context in the admission middleware and carry it through existing internal coordinator context to semantic.rs. Use RequestAttribution.user_id for selector child work, preserving the same key as the outer request. Reserve each retained selector body against the same global and principal totals, using the captured public policy rather than MAX_RAW_BODY_BUDGET_BYTES; retain the existing fixed selector ceiling for local/inherit. Do not widen public request structs. A selector reservation is released when the selector request's retained body is dropped; it is not tied to the caller's eventual downstream response stream.

**Refusal mapping.** Preserve 429 and Retry-After: 1. Extend the existing x-eggpool-admission-scope vocabulary with body_global, body_principal, and body_principal_state_capacity; keep the existing rate scopes unchanged. Use bounded detail text that names the exhausted scope only. When more than one bound would fail, classify global first, then principal, then principal-key capacity, consistently in unit and HTTP tests.

**Storage and security.** None. No migration, new secret-bearing input, log field, or diagnostic counter.

## 7. Ordered work packages

### Work package A — Resolve posture policy

Intent: scope the new limit to explicit public capacity without changing existing local/inherited behavior.

Required changes: define the code-owned public aggregate and share constants with the public capacity vocabulary; resolve them once from the leased generation; retain the exact existing local/inherit ceiling formula. The public 64 MiB share is independent of server.max_request_body_bytes.

Acceptance evidence: table-driven tests cover declared public, explicit local, inherited local, and inherited public-profile capacity; live limits at default, 256 MiB, above 256 MiB, and 1 GiB; expected 512/64 MiB public caps; and unchanged local/inherit effective ceilings. Tests prove a configured live limit larger than the aggregate or per-user byte cap is refused by the applicable resource scope rather than misreported as an application body-size violation.

### Work package B — Atomic keyed ledger and lifecycle

Intent: cap one principal without introducing accounting races or unbounded key state.

Required changes: one lock-protected global-plus-principal ledger; typed acquisition/growth failures; active-only key allocation; no active-key eviction; exact release and cleanup when the final guard drops; no key allocation for zero-byte reservations.

Acceptance evidence: deterministic unit tests for exact global and per-user limits, overflow, partial growth, exact-once release, key-cap refusal, and key reuse after release. A barrier-synchronized multi-thread test races global and per-user acquisitions/growth and proves neither counter exceeds its bound and failed reservations change neither counter.

### Work package C — Attribute all retained bodies

Intent: ensure direct and selector-generated bytes use the same originating principal and generation snapshot.

Required changes: pass the private budget context to semantic.rs; charge the serialized selector body to the same principal and global ledger; replace the selector's fixed global ceiling only for declared public; keep all public request shapes and request semantics unchanged.

Acceptance evidence: under declared public, a selector test proves a request's internal serialized body increments the same user's charge, is refused at that user's share while another user's share remains available, and releases on every selector exit. The selector test also proves the internal dispatch uses the captured generation policy and never falls back to unkeyed global-only reservation. A separate local/inherit test preserves the existing fixed selector ceiling and global-only accounting.

### Work package D — HTTP refusal and integration cases

Intent: make resource backpressure actionable and prove reload/contention behavior on the actual admission path.

Required changes: attach the three body-budget scope values and bounded detail strings to early and grow-time refusals; preserve rate refusal scope/status unchanged.

Acceptance evidence: real-socket tests distinguish rate, global-byte, per-user-byte, and principal-key-capacity refusal; hold one principal at its share while a second principal is admitted with global capacity remaining; separately fill the aggregate budget with multiple principals and prove a third request receives a global refusal. Extend the live-generation test for old/new body limits and budget snapshots, and the stream-handoff test for release while a downstream response stream remains open.

## 8. Failure, cancellation, restart, contention semantics

- Content-Length above the leased generation's request limit remains an early 413. Malformed lengths remain 400. Observed bytes remain bounded by the same leased request limit. Raw-budget refusal during initial reservation or growth is 429 with Retry-After and the precise body scope.
- Global and principal accounting is checked and committed under one lock. Global is checked first, then the per-user ceiling, then active-key capacity; that ordering determines the public refusal scope when several conditions fail. No partial charge remains after failure.
- The ledger is process-wide across generations. A live decrease does not revoke or shrink an old request's captured reservation policy; old reservations remain in the global total until released. New requests use their newly acquired generation's request limit and policy. If old reservations leave total usage above a new request's lower ceiling, new requests can receive a global refusal until usage drains. No active key is evicted to make room.
- deployment.capacity is restart-required, so an in-process reload cannot switch between local/inherit and declared-public body policy. server.max_request_body_bytes remains live. Its update changes only newly admitted requests; it does not rewrite an old request's accounting policy.
- A principal at its share is refused without queueing. A global-full refusal may deny every principal until reservations release; no test or wording may promise otherwise.
- The guard remains with each retained raw body owner. The HTTP handler's reservation drops at handler return when the ingress bytes are no longer retained; the streamed response body may continue independently while its GenerationLease remains in the body task. Selector bytes have their own guard and lifetime within the internal selector execution.
- Cancellation, disconnect, parser failure, coordinator failure, and panic unwinding drop their guards. Restart clears all in-memory counters; no recovery or durable accounting is needed.

## 9. Compatibility and migration

No schema or migration. server.max_request_body_bytes keeps its name, validation range, default, and Live reload classification. deployment.capacity keeps its vocabulary and RestartRequired classification. EggServe's 1 GiB transport ceiling is unchanged.

For explicit local and inherited capacity, the effective aggregate formula, lack of per-user byte accounting, refusal status, Retry-After, and existing request behavior stay unchanged. This includes inherited public deployment profile: only explicitly declared public capacity opts into the new budget.

Explicit public capacity changes to a 512 MiB aggregate raw-byte ceiling and a 64 MiB per-user cap. The configured per-request limit remains a separate maximum and can be higher than either resource budget; a request within that limit can therefore receive a byte-budget 429. Document this plainly. No admission-rate setting, auth behavior, public request shape, wire behavior, or persistence changes.

## 10. Required tests

- rust/src/request/resource_budget.rs unit tests: local/inherit/public policy resolution; exact limits and overflow; atomic global+principal acquire/grow/release; active-key capacity and cleanup; concurrent race invariants. Keep the global ledger tests serial.
- rust/src/coordinator/semantic.rs tests or a focused coordinator test: selector-generated body inherits the user's key and captured policy, charges both global and user totals, and releases on all exits.
- rust/tests/server_transport.rs: two identified principals under public contention; one principal refusal while another is admitted with global headroom; separate global exhaustion; key-cap refusal and recovery after the active reservation drops; distinct scope headers versus rate limiting.
- Extend body_admission_uses_each_requests_leased_generation_limit to prove old admissions keep their captured policy after a live body-limit reload, new admissions use the new policy, and global usage remains charged until old owners release.
- Extend unknown_body_reservation_releases_at_stream_handoff so a downstream response stream remains open while another request by the same principal can reserve bytes; do not tie the raw-body guard to the stream task's GenerationLease.
- Preserve the existing declared/chunked oversize, disconnect, compact-route, and recovery tests. Test the configured 1 GiB request limit against the 256 MiB local/inherit clamp and the public 512/64 MiB resource caps; do not assert that a maximum-size configured request is always admitted.
- Rust tests run serially with --test-threads=1. Any concurrent race test must synchronize with a barrier/channel or observable fixture boundary and use a bounded timeout, not sleeps or yield-count loops.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo test --manifest-path rust/Cargo.toml --lib request::resource_budget -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run python scripts/validate_release_docs.py
```

Run the serial Rust tests from the repository root. The doc validator is required because docs/deployment.md is an expected update; no Python tooling lint matrix is needed for a plan/docs-only change.

## 12. Documentation updates

- docs/deployment.md: distinguish the live per-request maximum from the process raw-byte budget; document the declared-public 512 MiB aggregate and 64 MiB per-user caps, that local/inherit retain current behavior, and that a configured request maximum is not an admission guarantee.
- CHANGELOG.md: one entry describing explicit-public per-user raw-body backpressure and the distinct refusal scope.
- On implementation/closure, update the request-admission-wire roadmap milestone row and plans/registry.md through the owning planning change.

## 13. Acceptance criteria

- Explicitly declared public capacity uses a process-wide 512 MiB raw-body ceiling and a 64 MiB per-user ceiling; these are code-owned, with no new configuration leaf.
- A principal cannot hold more than its share, including selector-generated retained bytes. A different principal can still be refused when global capacity is exhausted; no contrary guarantee is made.
- Global, per-user, and per-principal-key-capacity refusals are distinguishable from each other and from rate refusal; resource refusals remain 429 with Retry-After and disclose no counts or identity.
- Active principal accounting is bounded by the existing max_tracked_principals setting, no active key is evicted, and final release removes empty key state and restores byte counters exactly.
- Global and per-principal accounting never diverge under concurrent acquire/grow/drop.
- Selector reserialization uses the outer request's principal and generation-scoped policy and no longer has an independent fixed 256 MiB ceiling for declared public; local/inherit retain it.
- Existing in-flight requests preserve their generation's body and budget policy across a live body-limit change; new requests use the new generation. Capacity posture changes remain restart-required.
- Explicit local, inherited local, and inherited public-profile capacity preserve the current aggregate formula and no-share behavior, proven by tests.
- Reservations track retained request bytes, not response-stream lifetime; the stream-handoff test demonstrates release while the response stream is still open.
- No migration, durable state, request/wire shape change, or raw-content diagnostic is introduced.

## 14. Stop conditions

Stop and report rather than improvise when:

- review requires another principal to be admitted while the global ceiling is full; that needs queueing/reserved capacity and is outside this milestone;
- a product requirement says every request up to server.max_request_body_bytes must be admitted despite the independent per-principal/global budget;
- the byte ledger would require a new configuration authority, durable state, auth change, or change to deployment.capacity reload classification;
- selector attribution cannot be carried through the existing internal context without widening public request compatibility shapes;
- preserving actual body ownership requires holding the guard for the downstream response stream or another owner not covered by the bounded scope here;
- the work expands to transport ceilings, runtime workers, provider fan-in, queueing, or performance claims.

## 15. Closure evidence required

- A requirement-to-evidence matrix covering the actual 512 MiB / 64 MiB policy values and the absence of a config leaf.
- Unit evidence for atomic global+principal updates, overflow, active-key cap, cleanup after release, and contention races.
- Loopback evidence naming the users and showing principal-share refusal while global capacity remains, plus a separate global refusal with multiple principals; include headers and Retry-After, not body contents.
- Selector-path evidence for inherited principal attribution and additional byte charging.
- Live reload evidence for old-generation retention/new-generation policy and the restart-required capacity posture.
- Stream-handoff evidence showing the response body can remain open after the raw-body reservation is released.
- Explicit local/inherit equivalence evidence, including inherited public deployment profile and a live limit above 256 MiB.
- Focused and full serial Rust verification results, plus release-doc validation. Report any remaining difference between raw-byte accounting and actual RSS; do not claim exact memory use.

## 16. Handoff notes

- The budget is resource admission, not authorization, rate limiting, or usage budget. It reads only the existing authenticated user identity; credentials, request content, and body bytes never enter the ledger key or diagnostics.
- Keep all counters and key cleanup in one short synchronous critical section. Never hold the ledger lock while reading a body or awaiting a coordinator.
- The 64 MiB per-user cap intentionally can be lower than the configured per-request maximum. Do not restore the previous impossible “a legal maximum request is always admitted” promise.
- The aggregate ceiling is also not a no-contention promise. If global capacity is fully reserved, other principals are refused until a guard releases.
- Existing local/inherit behavior is a compatibility boundary; only explicit deployment.capacity = "public" activates this policy.
- Rust tests are serial. Do not stage or modify artifacts/eggpool-eggfetch-030.
- Recheck the roadmap and registry status and all dependencies before implementation.
