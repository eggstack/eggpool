# Public Production Milestone 3 — Port identity and control-plane persistence

Status: implemented

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-3--port-identity-and-control-plane-persistence`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariant 4 (SQLite topology preserved) and the authorization/profile boundaries.
- `plans/000-long-term-specification.md#5-performance-posture` — no runtime or ceiling change.
- `plans/000-long-term-specification.md#6-non-goals` — no second domain implementation.

Applicable ADRs:

- Proposed: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md`.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`.

Primary class: infrastructure

## 1. Objective

Move the identity, session, registration, access-policy, security-event, account-registry, operator, and runtime-lifecycle persistence slices behind the Milestone 2 typed repository contract. Remove raw SQL and rusqlite types from those owners without changing authentication, CSRF, authorization, audit, CLI, console, or SQLite behavior. This is the first domain port and proves the contract on security-sensitive reads and writes.

## 2. Why this milestone is blocked

Hard dependency: `public-production` M002 must close so the persistence contract, schema manifest, and contract test harness exist. The plan is otherwise ready: the owned modules and their current tests are identified, and no schema change is planned.

## 3. Current implementation evidence

- Identity and sessions: `rust/src/identity.rs` (~90 SQL call sites) owns users, credentials, admin audit, and identity mutations; `rust/src/web_session.rs` (~14) owns browser sessions; `rust/src/server/middleware.rs` reads auth/session state; `rust/src/accounts/registry.rs` reads durable account state.
- Registration and policy: `rust/src/registration.rs` (~69) owns pending registrations, tokens, recovery, and throttles; `rust/src/server/registration.rs` owns HTTP handlers; `rust/src/model_policy.rs` (~70) and `rust/src/routing_policy.rs` (~8) own authorization/routing policy stores and revision handling.
- Security/control plane: `rust/src/security_events.rs` (~18) owns security event writes/retention; `rust/src/operations/operator.rs` (~33) owns operator administration; `rust/src/runtime_lifecycle/process.rs`, `generation.rs`, `recovery.rs`, and `rust/src/reload.rs` read/write lifecycle and reload state; `rust/src/server/mod.rs` has DB access for control-plane/runtime wiring.
- `rust/src/db/repositories.rs` is a shared repository module mixing several domains; only its identity/policy/session/audit/lifecycle portions are in this milestone.
- Existing tests include `on_prem_identity`, `on_prem_sessions`, registration/invitation/recovery tests, policy tests, and dashboard/operator tests. Their behavior is the regression baseline.

## 4. Invariants that must not regress

- No change to authentication, session lifetime, CSRF checks, login-failure throttling semantics, registration/invitation/recovery token digest/single-use behavior, password rules, admin fencing, audit actor identity, or security-event content.
- Personal credential scope, operator fences, and authorization decisions remain exactly where they are; this milestone changes persistence plumbing, not authorization logic.
- In-memory throttles stay in-memory in this milestone (they move behind ports in `public-production` M007); do not accidentally add DB writes to them here.
- No schema migration, no public route/status/response change, no config leaf, no new cache, no secret in logs or diagnostics, and no SQLite gate/runtime/ceiling change.
- Audit rows and mutations that are currently in one transaction remain in one atomic command; audit history and single-use token guarantees are not weakened.
- No SQL or rusqlite type enters an owned module; persistence code stays in the typed repository layer.

## 5. Scope

### In scope

- Typed repository operations for users/credentials, login failures, browser sessions, registration/invitation/recovery tokens and pending records, admin audit, model/routing policy profiles, security events, durable account-registry state, operator state, runtime lifecycle/generation/recovery records, and reload state.
- Moving the owned SQL from `identity.rs`, `web_session.rs`, `registration.rs`, `server/registration.rs`, `model_policy.rs`, `routing_policy.rs`, `security_events.rs`, `accounts/registry.rs`, `operations/operator.rs`, `runtime_lifecycle/{process,generation,recovery}.rs`, `reload.rs`, `server/middleware.rs`, `server/mod.rs`, and the owned portions of `db/repositories.rs` into the persistence layer.
- Atomic commands for operations that touch multiple tables or check-then-act: credential creation/change with session effects, single-use token consumption, role/credential mutations with audit, session rotation/revocation, policy revision writes, lifecycle generation updates, and security event writes.
- Contract tests for each owned operation and SQLite regression tests.

### Explicitly out of scope

- Money, budgets, billing, commercial plans, personal-upstream grants/bindings, coordinator/request persistence (`public-production` M004).
- Public site/offering/stats, catalog, health, telemetry, dashboard read models, task supervisor, and backup (`public-production` M005).
- Shared database throttles, PostgreSQL adapter, or cluster mode.
- Changing auth policy, adding password/2FA changes, adding SSO/IAM, changing CSRF semantics, or changing console presentation.
- Schema changes or migrations.

## 6. Required production changes

- Define and implement typed operations under the persistence boundary for:
  - **Identity/credentials:** create/update/delete users, look up by identity/credential, change password/role, admin audit insert/read, and credential-scope queries. Credential toggle/revocation with audit and session effects must be one transaction where currently atomic.
  - **Sessions:** create, lookup/validate, rotate, refresh idle/revocation timestamps, list, revoke, and retention deletion. Session authentication reads preserve read-kind classification and refresh-if-due behavior; no write transaction is added to an unmodified session read by accident.
  - **Registration/recovery/invitation:** pending-record create/read/consume/expire, selector+digest lookup, single-use consumption, resend/update timestamps, and cleanup. Consumption must remain atomic and single-use under concurrent attempts.
  - **Policy/authorization:** model policy/profile CRUD, routing policy read/write and revision bump, publication snapshot read, scope/credential bindings, and any policy revision metadata currently read through `db/repositories.rs`. Preserve optimistic/revision semantics.
  - **Security and operator:** security-event insert/read/retention, operator audit/state reads/writes, runtime generation/process/recovery state, and reload-state access. Preserve secret-free diagnostics and existing audit shapes.
  - **Accounts registry:** durable enabled-account lookup used by `accounts/registry.rs`; keep config snapshot semantics unchanged.
- Remove all raw SQL and rusqlite imports/types from the owned modules; callers receive typed values/results and preserve existing domain errors/status mappings. Any existing helper in `db/repositories.rs` used by these owners moves into a named domain repository module.
- For each owned operation that checks then mutates, record its atomic contract (what invariant, which unique constraint/row lock/conditional statement a PostgreSQL implementation must use) and keep it inside one command. Do not split transaction-owned operations into caller-visible read and write calls.
- Extend the contract suite with owned-domain cases (including concurrency-shaped cases for single-use tokens, policy revisions, session revocation, unique identity constraints).
- Update the raw-SQL/driver-import guard allowlist to remove the owned modules; do not shrink other milestones' allowances early.
- Preserve query-plan/index use; if a typed refactor would change an index-backed query, keep the same predicate/order and verify with focused tests or query-plan evidence. Do not add an index unless behavior/performance evidence requires a migration (stop condition).

## 7. Ordered work packages

### Work package A — Identity, credentials, sessions, and audit

Intent: port the highest-sensitivity auth path first with zero behavior change.

Required changes:

- Move identity/credential/admin-audit and browser-session SQL into typed repositories; implement create/update/revoke/lookup/session rotation/refresh operations.
- Keep constant-time credential checks and secret handling in the identity module where they belong; persistence returns only the stored verifier/digest material needed by the existing logic.
- Make credential revocation and session invalidation atomic where the current code already owns that transaction; do not weaken session revocation on password/role change.
- Preserve read-kind/read-count behavior and session idle refresh-on-due semantics.

Acceptance evidence: `on_prem_identity` and `on_prem_sessions` and focused auth/audit tests pass unchanged; raw SQL/driver imports are gone from `identity.rs`/`web_session.rs` and owned helpers; guarded transaction tests prove single-use session revocation/rotation constraints.

### Work package B — Registration, invitations, recovery, and account registry

Intent: port unauthenticated token flows with single-use and throttle semantics intact.

Required changes:

- Move registration/pending-account/token/selector-digest SQL and invitation/recovery operations into typed repositories; keep throttle maps in their current modules untouched.
- Ensure token consumption and pending-record consumption remain atomic and single-use under concurrent attempts; ensure cleanup/retention semantics stay unchanged.
- Port durable account-registry reads used by `accounts/registry.rs` without changing config-vs-durable resolution or error behavior.
- Preserve sessionless CSRF expectations and route behavior; no route changes.

Acceptance evidence: registration/invitation/recovery and account-registry tests pass; single-use consumption test rejects a second consume; raw SQL absent from owned modules.

### Work package C — Model/routing policy, security events, operator, and lifecycle state

Intent: finish the control-plane slice and remove the last owned SQL.

Required changes:

- Move model/routing policy profile reads/writes, revision handling, and snapshot reads into typed operations; preserve stored policy shape and fail-closed unreadable-snapshot behavior.
- Move security-event writes/reads/retention and operator/audit/lifecycle/reload state into typed repositories.
- Ensure audit writes and state mutations that are currently transaction-owned stay atomic; keep security event fields secret-free and preserve bounded retention queries.
- Port `server/middleware.rs` and `server/mod.rs` DB touches used for auth/control-plane, and the remaining owned portions of `db/repositories.rs`.

Acceptance evidence: policy, security-event, operator, lifecycle, reload, and dashboard/operator tests pass; no raw SQL or rusqlite import remains in owned modules; contract suite covers owned operations.

### Work package D — Guard tightening and domain contract coverage

Intent: lock the boundary and prepare the next slice.

Required changes:

- Remove the owned modules/paths from the raw-SQL/driver guard allowlist and add a guard failure on re-introduction.
- Add contract-suite cases for every owned atomic operation and unique/idempotency constraint; document each operation's PostgreSQL concurrency requirement for Milestone 6.
- Record which modules remain for the next porting milestones and confirm `db/repositories.rs` size decreased as expected.

Acceptance evidence: guard fails on a deliberate raw-SQL re-introduction in an owned module; contract suite passes; module census confirms only unported modules remain on the allowance list.

## 8. Failure, cancellation, restart, contention semantics

- Database errors continue to map to the same existing auth/console/CLI error classifications; failed commands roll back atomically and do not leak partial audit/session/policy state.
- Canceled futures drop the transaction/command exactly as before; no background retry is introduced. Existing session/token expiration and retention behavior is unchanged.
- Single-use token and session mutation races are resolved by the unique/conditional operation inside the command; under SQLite the single gate serializes them, and the contract records what PostgreSQL locking/constraint must enforce.
- Restart loses no new state; no new persistent format or schema. Existing startup migration and lifecycle recovery paths keep their current behavior through typed operations.
- No transaction is held across HTTP/auth boundary or a network/provider call.

## 9. Compatibility and migration

- No schema migration, config change, route change, or public response change. SQLite database v87 remains compatible.
- Internal Rust APIs may become typed repository calls; domain callers keep their existing error mapping and semantics.
- Existing data is read/written identically; audit/event rows and token digests retain representation and uniqueness rules.
- Rollback returns to the previous SQL implementation without data conversion.

## 10. Required tests

- Focused integration targets (where present): `on_prem_identity`, `on_prem_sessions`, `on_prem_user_access` or equivalent, policy/registration/security-event/dashboard tests.
- New/updated contract tests for every owned operation, including single-use token consumption, session rotation/revocation, unique identity constraints, policy revisions, audit atomicity, and lifecycle updates.
- Existing DB compatibility target: `cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1`.
- Tooling guards: raw-SQL/driver boundary guard, migration inventory, and plan guards via `uv run pytest tests/tooling/ -q --tb=short`.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
git diff --check
~~~

Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `architecture/deep-dive-database.md` — domain repository modules and ownership after the first port.
- `architecture/deep-dive-control.md` or the owning identity/security architecture document — only if persistence ownership changes a described boundary; keep behavior wording accurate.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, closure/status on completion.

## 13. Acceptance criteria

- All listed identity/session/registration/policy/security-event/account-registry/operator/lifecycle/reload modules contain no raw SQL or rusqlite types and call typed persistence operations.
- Existing auth, CSRF, session, token single-use, admin fence, policy revision, audit, security-event, CLI/console, and lifecycle behavior tests pass unchanged.
- Every owned multi-table/check-then-act operation is one atomic command with its PostgreSQL concurrency requirement documented and covered by the contract suite.
- In-memory throttles are untouched; no schema, config, route, or public response changed.
- Guard allowlist shrinks and fails on deliberate re-introduction; full verification passes.

## 14. Stop conditions

Stop and report rather than improvise when:

- `public-production` M002 is open or its contract cannot express an owned operation without raw SQL in the domain module;
- preserving auth/session/token semantics requires a schema change, a new table/index, or a behavior change;
- a transaction boundary or audit/session atomicity would be weakened;
- a secret, token digest, or raw credential would be exposed to a new caller or diagnostic;
- the port would change in-memory throttle semantics or add DB work to a hot auth read unintentionally;
- tests require editing closed closure records or weakening a guard.

## 15. Closure evidence required

- Ported-module list and diff summary; raw-SQL/driver guard showing owned modules removed from allowlist and a deliberate violation failing.
- Contract-suite coverage list with atomic operation invariants and PostgreSQL requirement notes.
- Focused auth/session/registration/policy/security/operator/lifecycle test results and full suite/tooling results.
- Exact commands run and results; confirmation no migration/config/route/dependency change.
- Plan status, roadmap row, registry row, closure record.

## 16. Handoff notes

Keep domain validation/authorization logic in its existing module; move storage shape and SQL only into typed repositories. Do not move in-memory throttles or coordination state to the database here; `public-production` M007 owns port selection and shared implementations. Preserve existing auth read/write classification—session authentication should not pay a write transaction unless the existing refresh rule says so. Audit rows and token consumption must stay transactionally tied to their mutations. Do not refactor unrelated control-plane behavior or add new admin features. The next plan, `public-production` M004, assumes the contract is exercised and these owned modules are raw-SQL-free; do not leave temporary compatibility SQL in them.
