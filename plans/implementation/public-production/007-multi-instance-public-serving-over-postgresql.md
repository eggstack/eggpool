# Public Production Milestone 7 — Multi-instance public serving over PostgreSQL

Status: blocked

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-7--multi-instance-public-serving-over-postgresql`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4 (qualified for PostgreSQL), 13 (profile/fail-closed exposure), and 14 (settlement evidence).
- `plans/000-long-term-specification.md#5-performance-posture` — no runtime/ceiling change; evidence gate preserved.
- `plans/000-long-term-specification.md#6-non-goals` — multi-instance public mode is the explicit proposed amendment, not a hosted multi-tenant service.

Applicable ADRs:

- Proposed: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — acceptance and `public-production` M006 closure are hard prerequisites.
- Proposed (must be accepted and implemented by `public-production` M006): `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — runtime/ceiling unchanged.
- Accepted: `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md` — operator-owned ingress, profile separation; `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement boundary.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite local topology unchanged.

Primary class: capability

## 1. Objective

Implement explicit multi-instance public serving over one shared PostgreSQL database behind an operator-owned load balancer. Keep one shared routing/eligibility/coordinator/wire/billing core; add selectable PostgreSQL-backed implementations for process-local coordination ports (admission fairness, token/request/member limits, raw-body per-principal budget, registration/invitation/login throttles, capacity permits, health/quota visibility, node/leader leases), classify and lease deployment-wide background tasks, and refuse node-local personal-upstream file mutation in multi mode. Single mode (SQLite or single-node PostgreSQL) remains unchanged. No runtime or transport ceiling change is authorized.

## 2. Why this milestone is blocked

Hard dependencies: `public-production` M006 must close (single-node PostgreSQL backend, schema/migration authority, contract tests) and ADR-0043 must be accepted. It also consumes the cap implementation from `routing-policy-capacity` M003 through an interface; that plan's local cap remains valid for single mode. Once the backend and decision are in place, this plan is ready: every process-local state owner, task, and configuration surface is identified.

## 3. Current implementation evidence

- **Runtime/serving:** `rust/src/main.rs` uses one `current_thread` Tokio runtime; `rust/src/server/mod.rs` sets `max_connections(1024)` and `max_in_flight_requests(1024)`. ADR-0040 measured no runtime/ceiling change; per-node ceilings remain.
- **Process-local limits:** `rust/src/request/admission_fairness.rs` holds per-principal/global 60-second buckets in a process-local map (public defaults 120/minute and 180,000/minute in `deployment.rs`); `rust/src/request/token_rate.rs` holds requested-token buckets locally; `rust/src/request/resource_budget.rs` holds a process-wide raw-body budget (512 MiB aggregate/public, 1/8 per principal) with per-principal state in a static mutex; `rust/src/registration.rs` has `RegistrationThrottle` in-memory maps; `rust/src/web_session.rs` holds login-failure throttles in static mutex maps.
- **Health/quota/affinity:** `rust/src/health/health_manager.rs` holds circuit breakers/backoff/quarantine state hydrated from `health/repository.rs`; `rust/src/quota/estimator.rs` holds EWMA and reserved-window mirrors with persisted snapshots hydrated per generation; `rust/src/model_router.rs` has advisory node-local affinity. Durable writes do not give other nodes bounded-fresh visibility.
- **Money/budget/settlement:** `rust/src/user_budget.rs`, `instance_budget.rs`, `billing/ledger.rs`, `billing/settlement.rs`, `billing/payments.rs`, and `coordinator/{publication,finalization,reconciliation}.rs` now use typed atomic operations from `public-production` M004, but multi-instance requires proving them with concurrent PostgreSQL sessions and ensuring no process-local cache/snapshot bypasses them.
- **Background tasks:** `rust/src/task_supervisor.rs` runs catalog refresh, retention cleanup, metrics/security-event flush, SQLite checkpoint/automatic backup, update checks, and billing/top-up delivery per process. Under PostgreSQL, SQLite checkpoint/backup are already disabled/refused by `public-production` M006; global task duplication remains.
- **Personal upstreams:** `rust/src/personal_upstream.rs` and `rust/src/operations/config_mutation.rs` mutate one node's config and env files. A fleet cannot share that write; member self-service add/remove must fail closed in multi mode, while operator-provisioned accounts work on every node.
- **Caps:** `routing-policy-capacity` M003 implements per-provider/provider-model/account concurrency caps with a bounded node-local queue and overflow, explicitly excluding cross-process coordination.
- **Sessions/policies:** user/session/policy/grant/content state is database-backed and shared through PostgreSQL; file config/provider credentials are not.
- **Existing tests:** single-node SQLite/PostgreSQL suites, coordinator concurrency tests, membership/admin/session tests, cap tests, task-supervisor tests, and the `public-production` M002 contract harness are the base for multi-process tests.

## 4. Invariants that must not regress

- Single mode, SQLite local, and single-node PostgreSQL behavior is unchanged: default `[cluster].mode = "single"`, existing in-memory ports, no new coordination DB round trips in single mode.
- One routing/eligibility/coordinator/wire/billing core serves all modes; cluster mode selects coordination implementations, not a second routing stack or different policy semantics.
- Multi mode requires operator-public profile and `[database].backend = "postgres"`; any other combination fails startup with a typed error. No local SQLite fallback exists even if PostgreSQL fails.
- Strict monetary/authorization state is never lease-cached: budgets, holds, prepaid balance, ledger, plan periods, credits, settlement, sessions, policies, grants, auth decisions all use PostgreSQL transactions/unique constraints. No overspend, negative prepaid, duplicate posting/period/credit, lost settlement, or authorization bypass.
- Deployment-wide safety limits are authoritative across the fleet, or explicitly documented as per-node physical limits; no silent multiplication. Permits are acquired before upstream submission and released on completion/cancellation/failure; node/leader leases use database time and fencing; crash release requires expiry; lease partition overlap is documented and not hidden.
- Background global tasks have one leader with fencing; node-local buffer flush runs per node without duplicate event identity; SQLite checkpoint/backup do not run under PostgreSQL.
- Node-local config/env mutation (including member personal-upstream add/remove) is refused in multi mode; config/secret parity across nodes is operator-owned and not distributed by EggPool.
- No runtime flavour or 1,024/1,024 transport ceiling change, no new public route/response shape, no public disclosure change, no payment contract change, and no secret/prompt/body in logs or coordination tables.
- No transaction/connection held across upstream streaming/provider I/O; SSE streams remain on their admitting node; no cross-node stream forwarding.

## 5. Scope

### In scope

- `[cluster].mode` configuration (`single` default, `multi`) with validation, restart-required reload classification, typed startup refusal for unsupported combinations, and secret-free diagnostics (mode, node identity, schema version, database reachability, lease leadership).
- Coordination port boundary and two implementations: existing local in-memory ports for `single`; PostgreSQL-backed shared ports for `multi`:
  - admission fairness (per-principal/global/member-tier), token-rate, request concurrency, per-principal raw-body retention budget (node aggregate remains local), registration/invitation/recovery/login-failure throttles;
  - provider/provider-model/account capacity permits consuming `routing-policy-capacity` M003 semantics and member-tier concurrency; node/leader leases with fencing epochs;
  - health/quarantine/backoff and quota window/reservation visibility with bounded refresh/invalidation and authoritative hard limits.
- Shared coordination tables/operations declared in the schema manifest (PostgreSQL-only tables allowed; SQLite schema unchanged), database-time operations, atomic bucket updates, lease acquisition/renewal/release, fencing, and bounded cleanup/expiry.
- Background task inventory/classification: deployment-wide tasks under leader lease with fencing and idempotent/fenced writes; node-local tasks per node with unique event identity; list the classification in docs/tests.
- Multi-mode refusal for member personal-upstream file mutation and any other node-local config/env mutation surface; operator provisioning of accounts/secrets remains supported. No config bus or secret distribution.
- Multi-process integration harness/tests against one PostgreSQL database: concurrent budgets/ledger/settlement, limit/throttle/cap fairness, task leadership/fencing, shared health/quota, cross-node sessions/admin CSRF forms, node crash/lease expiry, DB outage fail-closed, personal upstream refusal.
- Operator documentation: topology/LB, shared limits/permits and partition trade-off, config/secret replication duty, PostgreSQL HA/backup, task leadership, personal-upstream limitation, node drain/rolling change.

### Explicitly out of scope

- PostgreSQL HA/failover/backup/PITR implementation (operator-owned); load balancer/TLS/WAF/DNS (operator-owned).
- A new coordination service (Redis/Valkey/message queue), service discovery, or static node roster.
- Cross-node SSE streaming take-over/request forwarding, session affinity, or active-active request migration.
- Runtime/ceiling/transport/provider fan-in changes; capacity envelope claims (Milestone 9).
- Automatic config/secret distribution, node-local config mutation, or enabling personal self-service in multi mode.
- Changing public HTML/CSP/disclosure, billing/payment contract, or SQLite local schema/behavior.
- New public/admin routes beyond any existing operator diagnostics mechanism; if diagnostics need a console read, scope it explicitly and keep it secret-free.

## 6. Required production changes

- **Config/validation:** add `[cluster]` with `mode = "single" | "multi"` default `single`, restart-required reload classification, schema coverage tests, and config example/docs. `multi` requires `operator-public` profile and PostgreSQL backend; reject `local`, `inherit`, SQLite, or absent PostgreSQL capability at config validation/startup with a typed secret-free error. Derive a unique per-process node identity for diagnostics/leases (no static node list); document that a restarted node is a new identity and stale leases expire. No node-specific config fields are required.
- **Port abstraction/injection:** define narrow coordination ports in the owning modules (or a shared coordination boundary) with the existing in-memory implementations preserving today's single-mode behavior, and PostgreSQL-backed implementations selected only in `multi`. Do not fork routing/eligibility/coordinator logic or copy policy computations; ports return permit/deny decisions and state, while policy values come from the existing config/policy/window owners.
- **Shared limit/throttle semantics:**
  - Rate/fairness/token buckets use database time and atomic SQL (conditional updates/upserts) or bounded token leases that preserve "fleet total consumed + reserved never exceeds configured limit". Refusal status/body semantics stay as shipped. Handle DB failure fail-closed with existing storage-error mapping; no in-memory fallback in multi.
  - Per-principal raw-body budget is shared/lease-based while each node retains its local aggregate memory guard; both limits and refusal scopes/reporting stay distinguishable. Release/expiry semantics match existing reservation lifetime.
  - Registration/invitation/recovery/login throttles share per-peer/per-action budgets across nodes using database time; do not weaken CSRF/sessionless protections. Single-use tokens/sessions remain transactional.
  - Member-tier/profile request/token/concurrency limits are fleet-wide; policy snapshot reads remain fail-closed.
- **Capacity permits:** consume `routing-policy-capacity` M003 cap definitions for provider/provider-model/account and member concurrency. Acquire permit before upstream submit and release on all exits; use node lease association/fencing so a crash expires permits and a node whose lease lapsed stops new admissions until revalidation. Queue/overflow remains node-local (documented); no cross-node queue. Request refusal/overflow status semantics stay consistent with the cap owner. Do not edit the M003 plan/closure.
- **Health/quota visibility:** provide shared invalidation or bounded refresh for durable backoff/quarantine/health updates so committed state from any node is observed within a documented bound and on generation boundaries. Hard quota/concurrency limits must use durable atomic reservations/counters, not a stale local EWMA; advisory scoring may remain node-local within the declared refresh bound. Preserve health fail-closed hydration and score semantics.
- **Background task leadership:** classify every `task_supervisor` task kind. Global tasks (catalog refresh, retention cleanup, stale-request/period reconciliation not tied to a live request, update checker, billing/top-up delivery/expiry, any singleton maintenance) run only with a leader lease keyed by task kind, renewed while active, fenced with an epoch; takeover after expiry. Make their effects idempotent/fenced (existing unique keys/state guards or added fencing checks) so an old paused leader cannot commit duplicates. Node-local tasks (metrics flush, security-event buffer flush, provider pools/health observation, serving) run on every node; flush rows carry node/event identity so no loss/double-count. SQLite checkpoint/backup stay disabled under PostgreSQL.
- **Personal-upstream/config mutation refusal:** in `multi` mode, refuse member add/remove personal-upstream endpoints and any other code path that writes node-local config/env with a typed refusal and clear message; ensure no partial DB grant/binding is left behind on refusal. Document operator provisioning across all nodes. Do not disable existing grants/bindings reads for operator-provisioned accounts.
- **Node/DB failure and draining:** node crash stops its admissions/streams; capacity permits and task leases expire; reserved state is reconciled idempotently by surviving/restarted nodes without double settlement. Database outage causes new admissions/mutations to fail closed with existing storage errors; never open SQLite. Existing streams may drain/fail under transport/finalization semantics, with durable settlement retried rather than dropped. Operators drain a node via LB before restart; rolling migrations run once under advisory lock and nodes refuse schema mismatch.
- **Diagnostics:** secret-free startup line includes cluster mode, node identity, backend/schema, and whether shared coordination is active; task leader/lease transitions log bounded classifications (no payloads/secrets). No new public endpoint required. Record metrics/counters needed for Milestone 9 if existing telemetry owners can do so without new disclosure.

## 7. Ordered work packages

### Work package A — Cluster config, validation, node identity, and single-mode preservation

Intent: make multi mode explicit and fail closed without touching single behavior.

Required changes:

- Add `[cluster].mode`, validation/reload rows/schema tests, node identity/diagnostics, startup refusal matrix (multi + SQLite/local/inherit/no-feature), config example/docs.
- Keep `single` code path selecting existing in-memory implementations identically; add tests comparing single-mode behavior/side effects to baseline.

Acceptance evidence: all invalid combinations fail closed with typed secret-free errors; single-mode/SQLite and single-node PostgreSQL suites pass unchanged; diagnostics hide secrets.

### Work package B — Shared admission/abuse limits and body/rate/concurrency ports

Intent: make deployment-wide safety limits fleet-wide.

Required changes:

- Define/inject ports for admission fairness, token rate, member-tier limits, raw-body per-principal budget, registration/invitation/recovery/login throttles, and request concurrency.
- Implement PostgreSQL shared implementations with database time, atomic updates/leases, expiry/cleanup, and fail-closed DB error mapping; keep local implementations for `single` unchanged.
- Add multi-node tests for each limit with concurrent processes, cross-node refusals, expiry windows, and crash/lease cases using observable DB state/test clock rather than fixed sleeps.

Acceptance evidence: multi-process tests show fleet-wide limits cannot be exceeded by adding nodes; DB outage refuses admissions closed; single mode has no new DB calls per request; CSRF/sessionless protections remain.

### Work package C — Shared capacity permits, health/quota visibility, and durable state enforcement

Intent: prevent fleet-wide over-admission and stale routing state.

Required changes:

- Integrate `routing-policy-capacity` M003 caps and member-tier concurrency with shared permit leases/fencing; acquire/release on all submission/exit paths; node lease loss stops admissions; document queue locality and permit bound/partition semantics.
- Add shared health/quarantine/backoff and quota visibility (revision/invalidation or bounded refresh) and atomic durable quota reservations where limits bind; preserve hydration fail-closed and scoring behavior.
- Verify strict budget/ledger/settlement atomic operations under concurrent PostgreSQL sessions across nodes; remove any stale/local monetary cache path if found.

Acceptance evidence: concurrent multi-node permit test never exceeds cap under normal operation; node kill expires permits; health/quarantine and hard quota changes propagate within bound; concurrent budget/ledger/settlement tests show no double-spend/lost/duplicate state.

### Work package D — Background task leadership, personal-upstream refusal, node failure tests

Intent: make singleton work safe and remove node-local mutation from a fleet.

Required changes:

- Inventory/classify all task-supervisor kinds; implement leader leases/fencing for global tasks, make effects idempotent/fenced, keep node-local flush per node with unique identity; test leader failover and paused-old-leader duplicate prevention using observable boundaries.
- Refuse member personal-upstream add/remove and node-local config mutation paths in `multi` before any write; add tests ensuring no partial DB/config mutation; document operator provisioning.
- Add node crash/restart, lease expiry, DB outage fail-closed, draining/migration version mismatch tests; ensure settlement reconciliation idempotent and no SQLite fallback.
- Add startup/health diagnostics and docs; add any internal metrics needed for Milestone 9 without new disclosure.

Acceptance evidence: one leader per global task at a time and failover after expiry; old leader fenced; per-node flush produces no duplicate/lost events; personal-upstream refusal leaves state unchanged; DB outage fails closed; restart/expiry tests synchronize on observable lease state, not sleeps.

### Work package E — Multi-process integration matrix and documentation

Intent: prove the fleet behavior end to end and give operators truthful guidance.

Required changes:

- Build a multi-process test harness (N EggPool processes + one disposable PostgreSQL database + loopback provider) and run the integration matrix covering shared limits, caps, health/quota, tasks, sessions/admin forms, SSE stream behavior, node failure, DB failure, config refusal, and personal-upstream refusal.
- Document topology/LB, per-node vs fleet limits, permit/lease partition trade-off, config/secret replication, PostgreSQL HA/backup/PITR, task leadership, personal-upstream limitation, node drain/rolling upgrade, and no runtime/ceiling claim.
- Update architecture deep dives and operator docs.

Acceptance evidence: matrix passes locally/CI with no fixed sleeps (observable DB/fixture boundaries + bounded timeout); docs reviewed against implementation; no secrets in test logs/artifacts.

## 8. Failure, cancellation, restart, contention semantics

- **Database unavailable:** multi mode fails new admissions/mutations closed with existing storage error mapping; no node-local fallback or SQLite creation. Existing streams may drain/fail under transport/finalization semantics; settlement/finalization retries durably and idempotently when DB returns; no silent loss.
- **Node crash/pause:** node leases expire using DB time; capacity permits and global task leases become reusable after expiry; a paused old leader is fenced by epoch; in-flight streams on a crashed node terminate; reconciliation releases/finalizes pending state idempotently. A node whose lease lapsed must renew/revalidate before admitting new requests.
- **Lease partition trade-off:** shared rate/fairness permits follow the documented bound; capacity permit bounds are exact under normal operation/crash recovery and bounded-overlap under partition as ADR-0043 states. Monetary/authorization state never uses leases and remains strictly transactional.
- **Cancellation:** dropped admission/upstream request releases its capacity permit and any local reservation via an idempotent release/lifecycle path; a canceled waiting permit acquisition must not leak rows/locks; no connection/transaction held across upstream stream.
- **Contention:** shared buckets/permits use short atomic DB transactions and database time; avoid/measure hot-row bottlenecks in Milestone 9; one node's failure/latency must not deadlock others. Deadlock/serialization retries bounded and only for safe idempotent operations.
- **Rolling configuration/restart:** nodes may briefly run mixed config generations during operator rollout; no config bus. Schema migrations run before serving under advisory lock; version-mismatch fails closed. Shared coordination tables clean up expired rows with bounded retention/owner task.
- **Background duplication:** leader fencing plus idempotent/fenced writes prevent duplicate delivery/refresh/cleanup; node-local buffer event identity prevents duplicate/lost flush. SQLite checkpoint/backup do not run under PostgreSQL.

## 9. Compatibility and migration

- **Config:** new `[cluster].mode` restart-required, default `single`. Existing SQLite/local/single-PostgreSQL configs unchanged. `multi` requires SQLite excluded, operator-public profile, PostgreSQL backend/feature; failure names the unmet requirement without secrets.
- **Schema:** additive coordination tables (PostgreSQL-only if declared in manifest) via paired/own migration authority; SQLite schema v87 unchanged. Existing PostgreSQL single-node data remains valid; moving to multi applies the new migration before serving.
- **Behavior:** no public API/route/body/disclosure changes; shared limits return the existing refusal semantics, now enforced fleet-wide. No cross-node stream take-over; requests remain node-complete. Member personal-upstream self-service is unavailable in `multi` and documented; operator-provisioned accounts unchanged.
- **Mode change:** multi→single supported by draining extra nodes and running one node in single mode on the same PostgreSQL DB; leases expire/cleanup. single→multi uses same DB after migration. SQLite↔PostgreSQL migration is not provided.
- **Operations:** operator must supply equivalent config/secrets per node and PostgreSQL HA/backup; EggPool does not sync them.
- **No runtime/ceiling change:** per-node runtime and 1,024/1,024 ceilings unchanged; Milestone 9 measures fleet behavior.

## 10. Required tests

- Multi-process integration harness (N nodes + shared disposable PostgreSQL + loopback provider); no fixed sleeps—use DB lease rows, barriers, test clock/observable boundaries, bounded timeouts.
- Concurrent cross-node financial tests: budgets, holds, prepaid balance, ledger, settlement, plan periods, credit replay/conflict; assert no double-spend/duplicate/lost settlement.
- Shared limit tests: per-principal/global admission fairness, token rate, member-tier limits, raw-body per-principal budget, registration/invitation/login failure throttles, provider/provider-model/account caps; assert fleet cannot exceed configured bound in normal/crash scenarios and single mode unchanged.
- Task leadership/fencing tests: one global leader, failover after lease expiry, old leader cannot duplicate; per-node flush unique identity; SQLite maintenance disabled.
- Health/quota visibility tests within bound; hard quota/concurrency enforcement; session/admin CSRF across nodes; public pages/stats; SSE stream completes/cancels on admitted node and fails cleanly on node loss.
- Failure tests: DB outage fail-closed no SQLite fallback; node crash/restart lease expiry/reconciliation idempotency; personal-upstream refusal leaves no partial state; config refusal matrix; secret-free diagnostics.
- Existing default/no-default/SQLite/single-PostgreSQL suites, strict Clippy, tooling guards, schema parity/manifest guard, cargo deny/locked build remain green.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<disposable-database-url> cargo test --manifest-path rust/Cargo.toml --test <multi-instance-target> -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
git diff --check
~~~

Do not commit real database URLs/credentials; the placeholder is a disposable test environment URL. Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `docs/deployment.md`, `docs/configuration.md`, `rust/config.example.toml` — cluster mode, multi-node topology/LB, shared limits/permit semantics, config/secret replication duty, PostgreSQL HA/backup, rolling upgrade/drain, personal-upstream limitation.
- `architecture/deep-dive-database.md`, `architecture/deep-dive-runtime.md` or `deep-dive-request-lifecycle.md`, `deep-dive-background.md`, `deep-dive-health.md`, `deep-dive-routing.md`, `deep-dive-control.md` — coordination ports, leases/fencing, task classification, shared limit semantics, unchanged single-mode implementations, no runtime/ceiling change.
- `AGENTS.md` — cluster-mode and coordination invariant conventions if needed; preserve single SQLite gate statement for SQLite.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, closure/status.

## 13. Acceptance criteria

- `[cluster].mode` defaults to `single`; multi mode runs N nodes over one PostgreSQL DB behind an LB; invalid combinations fail closed; single SQLite/single PostgreSQL behavior unchanged.
- The routing/eligibility/coordinator/wire/billing core is one implementation; coordination ports select local vs PostgreSQL shared implementations; no routing fork or second policy calculation.
- Multi-process tests prove fleet-wide admission fairness/token/member limits, raw-body per-principal budget, abuse throttles, provider/provider-model/account caps, and member concurrency; DB outage fails closed; crash/lease expiry recovers; partition trade-off documented.
- Strict budgets/ledger/settlement/credits/plan periods are race-safe across nodes; no double-spend, negative prepaid, duplicate posting/period/credit, or lost settlement.
- Health/quarantine/backoff and quota visibility are shared within a declared bound and hard limits use durable reservations; advisory node-local caches remain bounded.
- Every global background task has one fenced leader with failover/idempotent effects; node-local flush runs per node without duplicated/lost events; SQLite checkpoint/backup disabled under PostgreSQL.
- Member personal-upstream/config file mutation is refused in multi mode with no partial state; operator-provisioned accounts work across nodes; config/secret replication and PostgreSQL HA/backup are documented operator duties.
- No runtime/ceiling/transport change, no public route/body/disclosure change, no new coordination service, no cross-node stream failover; all required checks pass and Milestone 9 is unblocked.

## 14. Stop conditions

Stop and report rather than improvise when:

- `public-production` M006 or ADR-0043 is incomplete/unaccepted;
- a safety limit would remain node-local without explicit documentation or would silently multiply;
- money/authorization would depend on a lease, cache, or stale snapshot;
- a global task cannot be made idempotent/fenced;
- shared permit correctness requires an unaccepted coordination service or changes ADR-0043's lease semantics;
- implementation drifts into runtime/transport ceiling changes, cross-node streaming, config/secret distribution, or a new public/admin route;
- personal-upstream refusal would leave partial DB/config state or break operator-provisioned accounts;
- tests would require fixed sleeps or weaken guards/closed records.

## 15. Closure evidence required

- Accepted ADR-0043 reference and `public-production` M006 closure reference.
- Configuration/validation/refusal matrix and single-mode preservation test results.
- Multi-process integration matrix results for limits, caps, budgets/ledger/settlement, health/quota, task leadership/fencing, sessions/admin, SSE, node crash, DB outage, personal-upstream refusal; evidence of observable-boundary synchronization/no fixed sleeps.
- Raw-SQL/schema guard and schema parity evidence for coordination tables; no change to SQLite schema/local behavior.
- Exact commands run/results (local vs CI truthfully); docs references; confirmation no runtime/ceiling/public-contract change.
- Plan status, roadmap row, registry row, closure record.

## 16. Handoff notes

Keep ports narrow and decision-oriented: port implementations return allow/deny, permit handles, lease/fencing state, or shared observations; policy values stay with config/profile/cap owners. Do not fork eligibility or coordinator logic for multi mode. Use database time for windows/leases and test clock/observable DB state—not fixed sleeps—in tests. No lease or local cache ever decides money or authorization; those paths are PostgreSQL transactions from `public-production` M004/M006. Be explicit about the capacity-permit partition overlap from ADR-0043; don't claim exact bounds under all partitions. Classify every task, including ones added while implementing; a missed task duplicates work. Refuse personal-upstream file mutation before any writes. Do not change runtime/transport ceilings; `public-production` M009 measures the fleet and any ceiling change needs its own ADR. Leave `routing-policy-capacity` M003's plan/closure untouched—consume its cap semantics.
