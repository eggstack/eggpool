# Public Production Milestone 3 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/003-port-identity-and-control-plane-persistence.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-3--port-identity-and-control-plane-persistence`

Repository baseline reviewed: `a48fd0be` (implementation head; work started after the M002 closure `bb5a7fc5`), schema head v87.

Implementation commits or pull requests:

- `510bfc96` — port identity and session persistence behind typed domain operations.
- `874130b1` — port registration, invitation, verification, and recovery persistence behind typed domain operations.
- `348e24bc` — port model policy, routing policy, reload, and runtime-lifecycle persistence behind typed domain operations.
- `64010568` — port operator, security-event, and fused admission persistence behind typed domain operations.
- `cd4db5ae` — move `AccountRepository` from `db/repositories.rs` into `db/domains/accounts.rs`.
- `a48fd0be` — add the owned-operation `ALL` catalog, extend the contract suite, tighten the boundary guard, and document the ported ownership.

## 1. Executive finding

Milestone 003 is closed. Raw SQL and rusqlite types left the identity,
session, registration, model/routing policy, security-event, operator,
account-registry, reload, and runtime-lifecycle domain modules for typed
operations under `rust/src/db/domains/`. The calling domain modules keep
validation, authorization, password and token hashing, constant-time digest
checks, CSRF checks, in-memory throttles, error mapping, and cache/snapshot
decisions. `server/middleware.rs` uses the fused credential and admission
read through the existing single gate; `AccountRepository` moved into a named
domain module and `db/repositories.rs` shrank from 4,411 to 4,302 lines.

Every owned operation declares an `OperationSpec` in its `*_operation_spec`
function (operation kind, snapshot read or atomic command with a locking
requirement and named constraints), exposes `ALL` for the contract suite, and
states what a PostgreSQL backend must enforce in M006. The reusable contract
suite now covers 18 cases: its original 11 plus an owned-operation contract
catalog over 102 declared operations across 11 namespaces and six behavioral
cases (unique identity constraints, single-use token consumption, session
revocation, model policy revision, audit atomicity, and reload rollback). A
deliberately broken fixture fails the new session case as well as the original
round-trip case.

The raw-SQL/driver boundary guard shrank from 37 to 29 unported modules; every
remaining entry belongs to M004 or M005. The guard fails when SQL or a driver
import is reintroduced into any of the 11 ported paths, and the persistence
scanner verifies zero SQL quotes and zero driver-import lines in each ported
module. No schema migration, configuration leaf, route, dependency, response,
or runtime/ceiling behavior changed; the single SQLite connection/gate/worker,
WAL/NORMAL, checkpoint/backup, and streaming bridge are untouched.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Identity, sessions, audit, and credential persistence are typed operations with no SQL in the owner | `rust/src/db/domains/{identity,session}.rs`; `rust/src/identity.rs`, `rust/src/web_session.rs`; scanner counts `(0, 0)` for both owners | pass | Password/token hashing, constant-time comparison, login throttles, and error mapping stay in the domain modules. |
| Registration, invitation, recovery, and account-registry persistence are typed operations with atomic single-use consumption | `rust/src/db/domains/{registration,accounts}.rs`; `rust/src/registration.rs`; `AccountRepository` in `rust/src/db/domains/accounts.rs` | pass | Throttle maps and token hashing stay in `registration.rs`; token and pending-record consumption remain one command; registry resolution/error behavior is unchanged. |
| Model/routing policy, security-event, operator, reload, and lifecycle persistence are typed operations with fail-closed reads | `rust/src/db/domains/{model_policy,routing_policy,security_events,operator,reload,lifecycle}.rs`; `rust/src/model_policy.rs`, `routing_policy.rs`, `security_events.rs`, `operations/operator.rs`, `reload.rs`, `runtime_lifecycle/recovery.rs` | pass | Domain modules keep validation, caches, snapshot assembly, audit/security-event content, reload transaction/pointer coordination, and compensation ownership; no schema or behavior change. |
| Middleware and server DB touches for auth/control-plane use the typed boundary | `rust/src/server/middleware.rs` uses `db::domains::admission::credential_admission`; `rust/src/db/domains/admission.rs`; `fused_admission_read` and `server_auth` targets pass | pass | One `ReadKind::CredentialAdmission` gate acquisition is preserved; the identity-vs-policy error split remains; `request/admission_facts.rs` remains the owner until M004. |
| Every owned multi-table/check-then-act operation is one atomic command with its PostgreSQL requirement documented | `*_operation_spec` in all 11 domain modules; `ALL` on each operation enum and `AccountOperation`; `ContractCase::OwnedOperationContracts` in `rust/tests/persistence_contract.rs` | pass | 102 operations are checked for unique domain-prefixed names, coherent kind/concurrency, and non-empty locking/constraint declarations; the established `web_sessions.*` namespace is preserved. |
| Contract suite covers owned operations and the security-critical atomic invariants | `rust/tests/persistence_contract.rs`: 18 `ContractCase` values; six new behavioral cases; broken fixture fails `SessionRevocation` | pass | Cases exercise identity uniqueness, single-use token consumption, session revocation, policy revision, audit atomicity, and reload rollback through public domain APIs; a future PostgreSQL fixture implements the same trait. |
| Raw SQL and driver imports are gone from every owned module, the allowlist shrinks, and reintroduction fails | `tests/tooling/test_persistence_boundary.py`: `ALLOWED_UNPORTED` 37 → 29; `test_boundary_guard_fails_on_reintroduced_sql_in_a_ported_module` | pass | All 29 remaining entries are M004/M005 modules; the new test injects SQL and a driver import into each of the 11 ported paths and requires the guard to fail. |
| Existing auth, CSRF, session, registration, policy, audit, CLI/console, and lifecycle behavior tests pass unchanged | `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1` | pass | 130 test binaries, 2,123 passed, 0 failed, exit 0; includes `on_prem_identity`, `on_prem_sessions`, `public_registration`, `on_prem_model_policy`, `routing_policy`, `runtime_lifecycle_r007`/`r011`, `operations_o002`–`o010`, `fused_admission_read`, `server_auth`, `database_compatibility`, and `schema_manifest`. |
| No schema, migration, config, route, dependency, or runtime/ceiling change | `git diff --stat bb5a7fc5..HEAD -- rust/assets rust/Cargo.toml rust/Cargo.lock rust/src/config.rs rust/src/server/mod.rs` is empty; schema head v87 and 87 migration checksums unchanged | pass | Tooling schema/migration guard passes; no new connection, pool, transaction path, cache, or background task exists. |
| Default and no-default builds, formatting, and strict lint pass | fmt check, strict Clippy default and no-default, no-default `cargo check` | pass | All exited 0 on macOS arm64; no CI run is claimed. |
| Documentation and closure records describe the ported ownership accurately | `architecture/deep-dive-database.md`, `architecture/overview.md`, `.opencode/skills/architecture/SKILL.md`, closure citation correction in `plans/closure/operations-cli/004-status.md` | pass | The new M003 section states the domain modules, contract catalog, guard baseline, and the PostgreSQL requirement handoff. |

## 3. Production implementation evidence

- `rust/src/db/domains/identity.rs`: `IdentityOperation` (25 operations) and
  `identity_operation_spec`; typed user, credential, admin-audit, and access-state
  operations with `IdentityMutation` outcomes and atomic bootstrap/admin fences.
- `rust/src/db/domains/session.rs`: `SessionOperation` (5 operations),
  `session_operation_spec`, `SESSION_IDLE_WINDOW`; session issue, auth load,
  refresh, revoke, and user-wide revoke.
- `rust/src/db/domains/registration.rs`: `RegistrationOperation` (16
  operations), `registration_operation_spec`; pending records, email tokens,
  invitation issue/accept/revoke, verification, resend, recovery, and
  registration intake; `REGISTRATION_ACTOR` is consumed from its owner.
- `rust/src/db/domains/model_policy.rs`: `ModelPolicyOperation` (20
  operations), `model_policy_operation_spec`; profiles, rules, assignments,
  overrides, designations, and revisioned snapshot assembly.
- `rust/src/db/domains/routing_policy.rs`: `RoutingPolicyOperation` (8
  operations), `routing_policy_operation_spec`; exposure, model policy,
  metadata, revision reads, and audit.
- `rust/src/db/domains/security_events.rs`: `SecurityEventOperation`
  (`Flush`), `security_event_operation_spec`; atomic bounded flush with
  secret-free typed rows and test-only seed helpers.
- `rust/src/db/domains/operator.rs`: `OperatorOperation` (16 operations),
  `operator_operation_spec`; model-info refresh/list/show/repair, aliases,
  cost reads/pricing snapshots/apply/repair, and dashboard explain reads.
- `rust/src/db/domains/lifecycle.rs`: `LifecycleOperation` (2 operations),
  `lifecycle_operation_spec`; affected-account count and crash-recovery event.
- `rust/src/db/domains/reload.rs`: `ReloadOperation` (4 operations),
  `reload_operation_spec`; auth rows, snapshot validation, and transactional
  apply/restore inside the reload owner's transaction.
- `rust/src/db/domains/admission.rs`: `AdmissionOperation` (`CredentialRead`),
  `admission_operation_spec`; one-gate fused credential and admission read.
- `rust/src/db/domains/accounts.rs`: `AccountRepository` moved from
  `db/repositories.rs`; get/list/sync-from-config preserved.
- `rust/src/db/contract/operation.rs`: `AccountOperation::ALL`.
- `rust/tests/persistence_contract.rs`: 1,588 lines; 18 contract cases; the
  owned-operation catalog and six behavioral observations; broken-fixture proof.
- `tests/tooling/test_persistence_boundary.py`: 29-module allowance and the
  deliberate-reintroduction test.

Domain owners modified to call the typed operations: `identity.rs`,
`web_session.rs`, `registration.rs`, `model_policy.rs`, `routing_policy.rs`,
`security_events.rs`, `accounts/registry.rs`, `operations/operator.rs`,
`reload.rs`, `runtime_lifecycle/recovery.rs`, and `server/middleware.rs`.

## 4. Verification executed

### Commands run

All commands were run locally on macOS arm64 (local verification; no CI run is
claimed).

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- Formatting check exited 0; strict Clippy (default and no-default) and the
  no-default `cargo check` exited 0.
- Full workspace serial suite: 130 test binaries reported
  `test result: ok`, 2,123 passed, 0 failed, `cargo_exit=0`. This includes the
  focused auth/session/registration/policy/security/operator/lifecycle targets.
- Focused `persistence_contract` target: 5 passed, 0 failed.
- Tooling: `tests/tooling/` 599 passed, 1 skipped; Ruff format reports 119
  files already formatted; Ruff check reports all checks passed; Pyright reports
  0 errors, 0 warnings, 0 informations; `scripts/validate_release_docs.py`
  reports pass over 7 documents; `git diff --check` is clean.

No PostgreSQL adapter or concurrent-session execution was exercised in this
milestone; the contract suite runs on SQLite sequentially, and each operation's
PostgreSQL locking/constraint requirement is declared for M006/M009. No live
operator session was driven end to end.

## 5. Invariant review

- No change to authentication, session lifetime, CSRF checks, login-failure
  throttling semantics, registration/invitation/recovery token digest or
  single-use behavior, password rules, admin fencing, audit actor identity, or
  security-event content. The `on_prem_identity`, `on_prem_sessions`,
  `public_registration`, and `on_prem_invitations` tests pass unchanged in the
  full suite.
- Personal credential scope, operator fences, and authorization decisions stay
  in the domain modules; the milestone moves storage only. `identity.rs`,
  `web_session.rs`, `registration.rs`, `model_policy.rs`, and
  `routing_policy.rs` retain validation and policy code.
- In-memory throttles stay in-memory: `RegistrationThrottle` and the
  `web_session` login/personal-token buckets are untouched by the port; no DB
  write was added to them.
- No schema migration, config leaf, public route/status/response change, new
  cache, secret in logs/diagnostics, or SQLite gate/runtime/ceiling change. The
  single connection, gate, worker, WAL/NORMAL, checkpoint/backup, and streaming
  bridge are unchanged.
- Audit rows and mutations that share one transaction remain one atomic
  command: 102 operations declare `OperationKind`, `SnapshotRead`, or
  `AtomicCommand { locking, constraints }`; all multi-table commands name
  their lock or unique constraint. The contract suite observes the audit
  atomicity, single-use token, and reload rollback invariants.
- No SQL or rusqlite type is in an owned module: the scanner reports `(0, 0)`
  for all 11 ported paths, all other M003 modules, and the server middleware;
  SQL and row mapping live only under `rust/src/db/`.

## 6. Failure and recovery review

- Database errors keep their existing classifications: domain wrappers map the
  typed operations' `DatabaseError` through their existing error enums, and
  `PersistenceError` classification is unchanged from M002.
- Failed commands roll back atomically: the contract suite's
  `AuditAtomicity` case proves a refused privileged mutation leaves the user
  state and `user_admin_audit` count unchanged; `ReloadUpdateAtomicity`
  injects an apply failure and proves the generation pointer and persisted
  providers/accounts remain unchanged.
- Single-use token and pending-record consumption stay atomic: the
  `SingleUseTokenConsumption` case observes one successful consume and a
  rejected replay with one user row; the underlying SQLite single gate
  serializes attempts, and the operation spec records the constraint a
  PostgreSQL backend must enforce.
- Session revocation stays atomic with credential/user mutations: the
  `SessionRevocation` case proves a revoked session and a user-wide revocation
  reject previously valid sessions. Password reset, admin reset, user disable,
  and recovery continue to revoke sessions in the same transaction they own.
- Cancellation and restart: no new background retry, task, lock, or stored
  state was introduced. Canceled futures drop a `Database` call or transaction
  exactly as before; restart relies on the existing migration/ledger path and
  startup recovery.
- Malformed input and fenced browser-admin mutations: validation stays in the
  domain modules, and the existing `SessionFence` checks in the typed
  operations reject a revoked admin session before mutation.
- Contention: every operation runs through the existing single SQLite gate; no
  new waiter or contention surface exists.

## 7. Migration and compatibility review

No schema, migration, configuration, protocol, route, dependency, or public
response change. Schema head remains v87 with 87 migration files and
`checksums.json` unchanged; the schema manifest, migration inventory, and
boundary tooling guards pass. No existing data representation, audit row shape,
token digest, or uniqueness rule changed.

Internal Rust APIs changed to typed `db::domains` calls; the public
`db::repositories` re-exports used by callers remain (`Account` and
`AccountConfig` stay there, `AccountRepository` is re-exported through
`db`). Existing `Database` callers and `DatabaseError` behavior are
unchanged. Rollback is the reverse code change; no data conversion is needed.
The remaining SQLite-specific modules are unchanged; no second domain
implementation was added.

## 8. Security review

- No new endpoint, listener, outbound call, authority, role, CSRF rule,
  password rule, or operator surface.
- Secrets and credentials stay out of persistence additions, diagnostics, logs,
  and the contract suite: the ported operations return only stored verifier and
  digest material needed by the existing domain logic; token hashing, constant
  time comparison, generation, and throttles remain in the domain owners.
- No raw prompt, request body, cache key, or API key is stored or logged by the
  new operations; the schema and row types carry no new secret field.
- Fencing: browser-admin mutations keep `SessionFence` validation inside the
  owning transaction; the fused admission read keeps the identity-vs-policy
  error split and one gate acquisition.
- Audit behavior is preserved: admin audit rows are written in the same
  transaction as their mutation; the contract suite proves a refused mutation
  writes no audit row; security-event rows remain secret-free.
- Dos bounds and redaction are unchanged; no input surface was added.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` now names `domains/` in the ownership
  paragraph and has a "Domain persistence port (public-production M003)"
  section describing the ported modules, ownership split, operation specs,
  contract suite, guard baseline, and M006 PostgreSQL handoff.
- `architecture/overview.md` §9 names `domains/` and `contract/`.
- `.opencode/skills/architecture/SKILL.md` database/assets guidance lists
  `domains/`, `contract/`, and `schema_manifest.rs`.
- `tests/tooling/test_member_request_log.py`, `test_retention_configuration.py`,
  `test_registration_surface.py`, and `test_model_info_supply.py` were
  repointed to the new typed persistence owners (no behavioral assertion was
  weakened); `test_persistence_boundary.py` pins the 29-module allowance and
  the deliberate-reintroduction failure.
- `plans/closure/operations-cli/004-status.md` received a factual citation
  correction: its operator cost citations now resolve to the current
  `operations/operator.rs` lines and the moved `db/domains/operator.rs`
  persistence lines after M003 reduced `operations/operator.rs`. No behavior
  or finding changed.
- No operator command, configuration key, diagnostic procedure, or recovery
  instruction changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The `SessionOperation` specs keep the established `web_sessions.*` operation namespace rather than a `session.*` prefix. | Naming is inconsistent with the module name; every operation is still declared, unique, and validated under the existing namespace. | None for M003; a rename would change public operation identifiers and requires its own change. |
| low | The contract suite runs on SQLite sequentially; PostgreSQL row-lock/unique/optimistic requirements are declared for all 102 operations but not exercised concurrently. | SQLite's serialized gate does not prove the PostgreSQL concurrency contract. | Run the same contract suite with concurrent sessions against PostgreSQL in M006/M009. |
| low | 29 modules remain in the unported allowance (`billing/*`, `coordinator/*`, `public_*`, the remaining `operations/*`, `user_budget`, and others). | The guard intentionally permits their current SQL/driver counts and rejects any increase or new offender; those domains are not yet ported. | Ported by M004 and M005, shrinking the allowance in each milestone. |
| low | `db/domains/admission.rs` still calls `request/admission_facts.rs::read_with_connection` inside the typed gate until M004. | The fused admission read is a typed operation but one fact owner remains outside `db/domains/`. | Port admission facts in M004; no raw SQL exists in the domain module. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 003 is closed and the next dependency may proceed. All exit
conditions are met: the owned identity/session/registration/policy/security-event/
operator/account-registry/lifecycle/reload modules contain no raw SQL or
rusqlite types; every owned operation is one declared typed operation with its
PostgreSQL concurrency/constraint requirement; the contract suite covers the
catalog and the security-critical atomic invariants; the guard allowance shrank
with the 29 remaining entries limited to M004/M005; no schema, migration,
config, route, dependency, or runtime behavior changed; and default/no-default
checks and the full serial suite pass.

The hard dependency that blocked `public-production` M004 —
`public-production` M003 closure — is satisfied. The registry's blocked-work
row for M004 is promoted to ready in the same commit as this record. M005
remains blocked on M004; M006 and M007 remain blocked on their own
dependencies; M009 remains blocked on M007 and M008. M010–M012 remain ready as
recorded.

## 12. Registry updates

Applied in the same commit as this record:
`plans/registry.md` moves the public-production M003 row in the
dependency-ready table to `implemented` with this closure record, removes the
public-production M004 row from the blocked-work table, adds the M004 row to
the dependency-ready table, and adds M003 to the recently-closed table; the public-production subsystem summary records M003
closed and M004 ready;
`plans/implementation/public-production/003-port-identity-and-control-plane-persistence.md`
moves its status from `active` to `implemented`;
`plans/subsystems/public-production-roadmap.md` moves the M003 row to
`closed` with this record's path and promotes the M004 row to `ready`.
