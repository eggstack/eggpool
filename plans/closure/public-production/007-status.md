# Public Production Milestone 7 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-7--multi-instance-public-serving-over-postgresql`

Repository baseline reviewed: `6f0b158c` (control-surface promotion `d4ab4ade`, implementation committed as `69b16738`), schema head v88.

Implementation commits or pull requests:

- `d4ab4ade` — promote `public-production` M007 to ready after the M006 closure.
- `69b16738` — implement cluster mode and shared PostgreSQL coordination ports, the PostgreSQL-only v88 coordination schema, durable permits/leases/visibility, task leadership and fencing, node-local flush identity, personal-upstream refusal, the multi-process harness, configuration reload classification, CI coverage, and operator documentation.

## 1. Executive finding

Milestone 007 is closed. `[cluster].mode` defaults to `single` and selects deployment-wide PostgreSQL coordination only when the deployment is `operator-public`, the backend is PostgreSQL, and the compiled `postgres` feature exists; every other combination fails closed with a typed secret-free error. Single mode constructs no shared coordination object and keeps its existing process-local implementations. One routing, eligibility, coordinator, wire, billing, and policy core serves both modes.

The implementation adds seven PostgreSQL-only coordination tables at v88 behind the shared persistence contract and schema manifest; SQLite remains at v87 with its schema, migrations, checksums, backup/checkpoint behavior, and local serving unchanged. Shared buckets, capacity permits, raw-body reservations, throttles, flush events, visibility generations, and node/leader leases use database time, atomic conditional statements, transaction-scoped advisory locks, and fencing epochs. Strict money and authorization state remains in the existing PostgreSQL transactions and is never decided by a lease or cache.

Every background task kind is classified: deployment-wide work runs under a fenced leader lease with idempotent effects, node-local flush work carries node and event identity, and SQLite checkpoint and automatic backup stay disabled under PostgreSQL. A two-node loopback harness over one disposable PostgreSQL schema covers inference and SSE, shared admission fairness and token/member limits, raw-body budgets, capacity permits, hard quota reservations, health and task failover, node kill, cross-node sessions and admin CSRF, database outage fail-closed behavior, and personal-upstream refusal. No runtime flavour, 1,024/1,024 transport ceiling, public route or response shape, public disclosure, coordination service, cross-node stream takeover, or settlement contract changed.

All Rust and tooling gates ran locally on macOS arm64 with PostgreSQL 17 over a Unix socket. The hosted CI job is authored and passes workflow hygiene; no hosted CI run occurred in this session and none is claimed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `[cluster].mode` defaults to `single`; `multi` requires the operator-public profile, PostgreSQL backend, and compiled feature; invalid combinations fail closed with typed secret-free diagnostics and restart-required reload classification | `rust/src/config.rs`, `rust/src/config_reload_policy.rs`, `rust/src/runtime_lifecycle/process.rs`, `rust/tests/cluster_mode.rs`, `rust/tests/runtime_lifecycle_r005.rs`, `rust/config.example.toml`, `rust/assets/runtime-manifest.json`, `tests/fixtures/runtime/compatibility-observations.json` | pass | `cluster_mode` passes 7 tests under the default feature set, including unknown/local/unmet-public refusal, restart-required membership, redacted `check-config` output, and startup refusal before binding. The compiled-feature refusal tests are excluded from the default-feature run and compile under the no-default check. |
| Shared admission fairness, member-tier and token-rate limits, per-principal raw-body retention with the node-local aggregate guard, and registration/invitation/recovery/login-failure throttles are enforced across nodes | `rust/src/coordination/mod.rs`, `rust/src/request/resource_budget.rs`, `rust/src/request/token_rate.rs`, `rust/src/request/limits.rs`, `rust/src/server/registration.rs`, `rust/src/server/middleware.rs`, `rust/tests/multi_instance.rs` | pass | `shared_admission_fairness_is_enforced_across_nodes`, `shared_global_admission_fairness_is_enforced_across_nodes`, `shared_public_raw_body_budget_is_enforced_across_nodes`, `shared_member_token_rate_is_enforced_across_nodes`, `shared_login_failure_throttle_refuses_other_node`, and `shared_registration_throttle_refuses_other_node` pass. |
| Shared capacity permits, durable health/quarantine/backoff visibility, quota reservation visibility, and atomic budget/ledger/settlement operations remain authoritative across independent sessions | `rust/src/coordination/mod.rs`, `rust/src/routing/router.rs`, `rust/src/routing/claim.rs`, `rust/src/routing/eligibility.rs`, `rust/src/routing/visibility.rs`, `rust/src/health/health_manager.rs`, `rust/src/health/quarantine.rs`, `rust/src/health/repository.rs`, `rust/src/catalog/cache.rs`, `rust/src/catalog/refresh.rs`, `rust/src/user_budget.rs`, `rust/src/db/domains/coordination.rs`, `rust/src/db/domains/usage.rs`, `rust/src/db/domains/catalog.rs`, `rust/src/db/domains/health.rs`, `rust/tests/multi_instance.rs`, `rust/tests/health.rs`, `rust/tests/quota.rs` | pass | `shared_hard_quota_reservation_refuses_other_node_and_reclaims`, `node_kill_expires_node_lease_reclaims_quota_and_fails_over_leader`, and `two_nodes_serve_inference_and_sse_over_one_postgres_schema` pass. Health and quota suites retain durable hydration and UTC database-time windows. |
| Every deployment-wide background task has one fenced leader; node-local flush work has unique node/event identity; SQLite checkpoint and automatic backup are disabled under PostgreSQL | `rust/src/task_supervisor.rs`, `rust/src/coordination/mod.rs`, `rust/src/db/domains/coordination.rs`, `rust/src/runtime.rs`, `rust/tests/multi_instance.rs` | pass | Global tasks acquire and renew a lease in database time with a fencing epoch; node-local flushes insert a unique `(node_id, event_kind, event_key)` row; leadership failover and lease expiry are synchronized on observable database lease state. |
| Member personal-upstream configuration and file mutation are refused in multi mode before any database or file write while operator-provisioned accounts continue to work | `rust/src/personal_upstream.rs`, `rust/src/server/dashboard/admin.rs`, `rust/tests/multi_instance.rs`, `rust/tests/on_prem_identity.rs` | pass | `member_personal_upstream_self_service_refuses_in_multi_mode` and `multi_instance_member_upstream_writes_refuse_before_db_or_file_changes` pass; the refusal leaves no partial grant, binding, or file change. |
| Cross-node browser sessions, sessionless public CSRF and admin CSRF remain valid; database outage fails closed without SQLite fallback and recovers after the database returns | `rust/src/server/auth.rs`, `rust/src/server/middleware.rs`, `rust/src/server/dashboard/admin.rs`, `rust/tests/multi_instance.rs` | pass | `cross_node_browser_session_and_admin_csrf` and `db_outage_fails_closed_and_recovers_without_sqlite_fallback` pass; no node-local database file appears. |
| One shared routing/eligibility/coordinator core selects coordination ports; PostgreSQL-only coordination tables are additive at v88 with schema parity, immutable checksums, and an unchanged SQLite v87 schema | `rust/src/coordination/mod.rs`, `rust/src/db/domains/coordination.rs`, `rust/src/db/schema_manifest.rs`, `rust/assets/db/postgres/088_coordination_tables.sql`, `rust/assets/db/postgres/checksums.json`, `rust/assets/db/schema_manifest.json`, `rust/tests/postgres_migrations.rs`, `rust/tests/schema_manifest_postgres.rs`, `rust/tests/schema_manifest.rs`, `tests/tooling/test_persistence_boundary.py`, `tests/tooling/test_postgres_schema_generation.py` | pass | The manifest holds 90 tables: 83 shared and 7 `postgre_sql`-scoped coordination tables with 8 indexes. SQLite migrations v1-v87 and their checksums are unchanged. Coordination SQL lives only in `rust/src/db/domains/coordination.rs`. |
| A multi-process integration harness and matrix prove the fleet behavior without fixed sleeps, synchronized on fixture and lease state within bounded timeouts | `rust/tests/multi_instance.rs`, `rust/tests/cluster_mode.rs`, `rust/src/coordination/postgres_tests.rs`, `.github/workflows/ci.yml` | pass | `multi_instance` passes 12 tests with two nodes, loopback provider, one schema, helper waits on observable database/fixture boundaries, and no fixed sleep. Coordination PostgreSQL tests pass 2. |
| Operator and architecture documentation describe cluster mode, topology/load balancing, shared limits and permit partition overlap, config/secret replication duty, PostgreSQL HA/backup, task leadership, personal-upstream limitation, and node drain/rolling change | `docs/configuration.md`, `docs/deployment.md`, `rust/config.example.toml`, `architecture/deep-dive-background.md`, `architecture/deep-dive-control.md`, `architecture/deep-dive-database.md`, `architecture/deep-dive-health.md`, `architecture/deep-dive-on-prem-user-access.md`, `architecture/deep-dive-request-lifecycle.md`, `architecture/deep-dive-routing.md`, `architecture/deep-dive-runtime.md`, `AGENTS.md` | pass | `uv run python scripts/validate_release_docs.py` validates all 7 release docs; no real database URL is committed. |
| No runtime or transport ceiling change, no public route/body/disclosure change, no new coordination service, no cross-node stream failover, and no settlement contract change | Full default and no-default gates, `rust/tests/public_site.rs`, `rust/tests/runtime_lifecycle_r005.rs`, `rust/tests/coordinator_lifecycle.rs`, diff review | pass | The runtime stays `current_thread`, the 1,024 connection and in-flight ceilings stay as shipped, coordination uses the existing PostgreSQL database, SSE stays on its admitting node, and public and settlement bytes are unchanged. |
| The authored hosted CI PostgreSQL job runs the new M007 targets successfully | `.github/workflows/ci.yml` | not run | No hosted CI run occurred in this session; section 10 records the low finding. |

## 3. Production implementation evidence

- `rust/src/config.rs`, `rust/src/config_reload_policy.rs`, and `rust/src/runtime_lifecycle/process.rs`: `ClusterMode` defaults to `single`; `[cluster].mode` is restart-required, validated against the operator-public profile, PostgreSQL backend, and compiled feature, and refuses invalid combinations with typed secret-free errors before startup binds a socket. Multi startup constructs `SharedCoordination`; single startup never does.
- `rust/src/coordination/mod.rs`: one shared coordination boundary owns node identity, node and leader leases with fencing epochs, shared rate/fairness/token buckets, member and global admission decisions, per-principal raw-body reservations, registration/login throttles, capacity permits with node-lease association, quota visibility revisions, health visibility refresh, shared flush-event identity, and bounded expired-row cleanup. It uses database time and short transactions; it owns no policy calculation and delegates stored operations to `rust/src/db/domains/coordination.rs`.
- `rust/src/db/domains/coordination.rs`: typed persistence operations for the seven coordination tables, including atomic conditional bucket updates, transaction-scoped advisory locks, capacity permit acquisition/release and expiry by node lease, raw-body reservation growth/release, throttle window updates, visibility revision bumps, leader lease acquire/renew with fencing, node lease renewal, flush-event insertion, and bounded cleanup. SQL and driver use stay inside `rust/src/db/`.
- `rust/src/routing/router.rs`, `rust/src/routing/claim.rs`, `rust/src/routing/eligibility.rs`, and `rust/src/routing/visibility.rs`: selection reads shared health/quota visibility and shared capacity permits through the coordination boundary without forking eligibility or policy logic; a permit is acquired before upstream submission and released on completion, cancellation, or failure; a lapsed node lease stops new admissions. Advisory scoring and queueing remain node-local and documented.
- `rust/src/request/resource_budget.rs`, `rust/src/request/token_rate.rs`, `rust/src/request/limits.rs`, `rust/src/user_budget.rs`, `rust/src/server/registration.rs`, `rust/src/server/middleware.rs`, and `rust/src/server/auth.rs`: shared admission fairness, member-tier and token limits, raw-body per-principal retention with the node-local aggregate guard, registration/invitation/recovery/login-failure throttles, and session/admin CSRF checks select shared implementations only in multi mode; single mode keeps the existing in-memory implementations.
- `rust/src/health/health_manager.rs`, `rust/src/health/quarantine.rs`, `rust/src/health/repository.rs`, `rust/src/catalog/cache.rs`, `rust/src/catalog/refresh.rs`, and `rust/src/db/domains/usage.rs`: durable backoff, quarantine, health, catalog-visibility, and usage-window state hydrate fail-closed, publish shared visibility revisions, and refresh within the declared bound; hard quota and concurrency limits use durable reservations and atomic counters rather than a local EWMA.
- `rust/src/task_supervisor.rs`: `GLOBAL_TASK_NAMES` (catalog refresh, retention cleanup, update checker, billing delivery) acquire a fenced leader lease; `NODE_LOCAL_TASK_NAMES` (checkpoint, metrics flush, security events, automatic backup) run per node, with flush events keyed by node, kind, and event key; SQLite checkpoint and automatic backup remain disabled or refused under PostgreSQL.
- `rust/src/personal_upstream.rs` and `rust/src/server/dashboard/admin.rs`: multi mode refuses member add/remove personal-upstream mutations and node-local config or environment writes before any write, leaving no partial grant or binding; operator-provisioned accounts and grants remain readable and usable on every node.
- `rust/src/db/schema_manifest.rs`, `rust/assets/db/schema_manifest.json`, `rust/assets/db/postgres/088_coordination_tables.sql`, `rust/assets/db/postgres/checksums.json`, and `scripts/generate_postgres_schema.py`: v88 adds the seven PostgreSQL-only coordination tables and eight indexes, generated from the one manifest, with embedded checksums and live parity validation; SQLite stays at v87, and the manifest records 90 tables with the PostgreSQL scope. The persistence boundary guard allows shared and `postgre_sql` scopes with no unported modules, and the schema-generation tests validate both generated PostgreSQL files.
- `rust/tests/multi_instance.rs`, `rust/tests/cluster_mode.rs`, `rust/src/coordination/postgres_tests.rs`, `rust/tests/postgres_migrations.rs`, `rust/tests/schema_manifest_postgres.rs`, `rust/tests/schema_manifest.rs`, `rust/tests/health.rs`, `rust/tests/quota.rs`, `rust/tests/on_prem_identity.rs`, `rust/tests/public_site.rs`, `rust/tests/runtime_lifecycle_r005.rs`, `tests/tooling/test_persistence_boundary.py`, and `tests/tooling/test_postgres_schema_generation.py`: focused coverage for the multi-node matrix, configuration refusal, migration v88 apply/upgrade/rollback, concurrent migrators, schema parity, visibility refresh, and boundary/tooling invariants. The multi-instance harness starts two real EggPool processes against one disposable PostgreSQL schema and a loopback provider, waits on observable lease/fixture state, and creates no node-local database file.
- `.github/workflows/ci.yml` and `scripts/validate_workflow_hygiene.py`: the PostgreSQL job now also runs `multi_instance` and `cluster_mode` serially, plus the `coordination::postgres_tests` library target, against the PostgreSQL 17 service. Workflow hygiene validates all 7 workflows.
- Documentation: `docs/configuration.md`, `docs/deployment.md`, `rust/config.example.toml`, the database/runtime/background/health/routing/control/request-lifecycle/on-prem-user-access deep dives, and `AGENTS.md` describe cluster mode, shared limits and permits, lease partition overlap, operator-owned PostgreSQL HA/backup and config/secret replication, task leadership, personal-upstream refusal, and node drain/rolling change.

No new coordination service, cross-node SSE takeover, runtime flavour change, transport ceiling change, public route or response shape change, payment contract change, or secret distribution path landed.

## 4. Verification executed

### Commands run

Run from the repository root. The local PostgreSQL 17 URL was supplied through `EGGPOOL_TEST_POSTGRES_URL` and is represented by a disposable-URL placeholder here; no real URL or password was committed.

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
EGGPOOL_TEST_POSTGRES_URL='<local-disposable-postgres-url>' cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL='<local-disposable-postgres-url>' cargo test --manifest-path rust/Cargo.toml --test multi_instance --test cluster_mode -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL='<local-disposable-postgres-url>' cargo test --manifest-path rust/Cargo.toml --lib coordination::postgres_tests -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_workflow_hygiene.py
git diff --check
~~~

### Results

- Formatting, strict default Clippy, no-default check, and no-default strict Clippy: pass, all exit 0.
- Full serial default Rust workspace suite against local PostgreSQL 17: pass, 136 targets with 2,191 passed, 0 failed, 5 ignored.
- Focused targets: `multi_instance` 12 passed; `cluster_mode` 7 passed under the default feature set; `coordination::postgres_tests` 2 passed; all 0 failed.
- `cargo deny check`: pass for advisories, bans, licenses, and sources; only existing duplicate and yanked warnings remain.
- Locked release build: pass, finished in 1m21s.
- Tooling suite: 605 passed, 1 skipped. Ruff format and Ruff check pass; Pyright reports 0 errors; `validate_release_docs.py` passes for 7 release docs; workflow hygiene passes all 7 workflows; `git diff --check` is clean.
- Environment: local macOS arm64 host with PostgreSQL 17 over a Unix socket. Hosted CI execution: not run. The full no-default test suite was not run in this session; the no-default check and strict Clippy passed.

## 5. Invariant review

- **Single mode is unchanged.** `[cluster].mode` defaults to `single`; single mode never constructs `SharedCoordination`, adds no coordination database round trip, and keeps every existing process-local limiter, throttle, health, quota, and affinity implementation. The default and no-default suites pass.
- **One policy core serves both modes.** Coordination ports return decisions, permits, leases, fencing state, and shared observations; policy values stay with configuration, profiles, window owners, and the existing cap owner. No routing, eligibility, coordinator, wire, or billing fork exists.
- **Strict money and authorization never use a lease or cache.** Budgets, holds, prepaid balance, ledger, plan periods, credits, settlement, sessions, policies, grants, and auth decisions use existing PostgreSQL transactions and constraints. Coordination leases cover liveness and capacity only, and the partition-overlap bound is documented per ADR-0043.
- **Limits are fleet-wide or explicitly node-local.** Shared fairness, token, member, throttle, raw-body, capacity, and concurrency limits are enforced from the shared database; each node retains only its documented aggregate memory guard and local queue. A permit is acquired before upstream submission and released on every completion, cancellation, and failure path.
- **Global tasks are fenced and node-local work is identity-keyed.** Every global task kind acquires one leader lease with an epoch; takeover after expiry fences the old holder. Node-local flush rows carry node, kind, and event identity, so a flush is neither lost nor double-counted. SQLite checkpoint and automatic backup do not run under PostgreSQL.
- **Personal-upstream mutation is refused before writes.** Multi mode refuses member self-service and node-local config or environment mutation with a typed refusal and no partial state; operator-provisioned accounts remain usable across nodes. No config or secret bus exists.
- **No runtime, ceiling, public contract, or stream topology change.** The current-thread runtime, 1,024 connection and in-flight ceilings, public routes and bytes, disclosure rules, settlement contract, and node-complete SSE streaming are unchanged. No transaction or connection is held across provider I/O, and no cross-node stream takeover exists.
- **Schema authority is singular and additive.** SQLite remains at v87 with immutable migrations and checksums; PostgreSQL adds v88 coordination tables only, generated from the one manifest and validated for live parity. No automatic SQLite data copy or dual write exists.

## 6. Failure and recovery review

- **Database unavailable:** multi mode fails new admissions and mutations closed through the existing storage-error mapping, creates no SQLite file, and performs no node-local fallback. Existing streams drain or fail under existing transport semantics, while settlement and finalization retry idempotently after recovery; the outage test proves refusal and recovery.
- **Node crash or pause:** node leases expire in database time; its capacity permits, raw-body reservations, and leader leases become reclaimable after expiry; a paused old leader is fenced by its epoch; in-flight streams on the crashed node terminate; surviving nodes reclaim quota and fail over leadership idempotently. The bounded wait observes database lease state and no fixed sleep.
- **Lease partition overlap:** shared rate and fairness permits follow the documented bound; capacity permits are exact under normal operation and crash recovery and bounded-overlap under partition per ADR-0043; monetary and authorization state never depends on a lease and stays transactional.
- **Cancellation:** a dropped admission or upstream request releases its capacity permit and local reservation through an idempotent release path; a cancelled waiting acquisition leaves no row or lock; no connection or transaction is held across upstream streaming.
- **Contention:** shared buckets, permits, and reservations use short atomic transactions and database time; deadlock or serialization retries are bounded and limited to safe idempotent operations. A stalled node cannot hold locks across provider I/O or block another node's independent operation.
- **Rolling change:** nodes may briefly serve mixed configuration generations during an operator rollout; schema migrations run before serving under the advisory lock and a node whose schema is ahead refuses to serve. Coordination rows expire under bounded retention owned by the existing cleanup task.
- **Duplicate delivery:** leader fencing plus idempotent or fenced writes prevent duplicate catalog refresh, retention cleanup, update checks, and billing delivery; unique node/event identity prevents duplicate or lost node-local flushes; SQLite checkpoint and backup do not run.
- **Malformed or unauthorized input:** configuration validation refuses invalid mode/backend/profile combinations without echoing secrets; sessionless public CSRF and cross-node admin CSRF remain enforced; personal-upstream refusal occurs before any write.

## 7. Migration and compatibility review

- SQLite remains the default with schema v1-v87, its checksum inventory, backup/restore, checkpoint, and local serving behavior unchanged. The logical schema head is v87 for SQLite and v88 for PostgreSQL.
- `088_coordination_tables.sql` is an additive PostgreSQL-only migration generated from the shared manifest and checksum ledger; existing single-node PostgreSQL data remains valid, and switching to multi applies v88 under the advisory lock before serving. New shared schema changes must continue to ship paired SQLite and PostgreSQL migrations while old migrations remain immutable.
- `[cluster].mode` is restart-required and defaults to `single`; existing single-node PostgreSQL and SQLite configurations are unchanged. Changing multi to single requires draining extra nodes and running one node, and no silent downgrade or SQLite fallback exists.
- No automatic SQLite-to-PostgreSQL import/export, dual write, cross-backend data copy, config distribution, or secret bus is introduced. PostgreSQL backup, PITR, replication, and high availability remain operator-owned and documented.
- No public route, request or response shape, status mapping, disclosure rule, or settlement contract changes. Coordination failures map to existing storage-failure behavior; no new public status code, header, or body was added.
- Rollback is bounded by the immutable checksum authority and schema-version checks: an older binary refuses a newer PostgreSQL schema, and a failed or cancelled migration rolls back its transaction without leaving a partial coordination table.

## 8. Security review

- Credentials remain only in the environment variable named by `[database].url_env`; configuration stores no database URL, validation rejects URL-like variable names without echoing them, and errors, logs, diagnostics, and `check-config` output redact the URL. The multi-process harness passes the URL through a scoped environment variable and asserts redaction.
- Coordination tables store bounded keys, node identity, counts, timestamps, and fence epochs only. They carry no prompt, request body, response body, cache key, token, password, provider secret, or raw error text.
- Node identity is generated per process with entropy and is not a static roster; a restarted node is a new identity and its stale leases expire. Fencing epochs prevent an expired leader from committing after takeover.
- Shared raw-body budgets retain per-principal reservations and a node-local aggregate guard, with separate refusal scopes. Release and expiry preserve the existing reservation lifetime and do not weaken admission.
- Registration, invitation, recovery, and login throttles remain shared per peer and action with database time; sessionless public CSRF and browser-session CSRF checks remain in force across nodes. Single-use tokens and sessions stay transactional.
- Personal-upstream and node-local configuration mutation are refused in multi mode before any database or file write, leaving no partial grant or binding. Operator-provisioned accounts and secrets stay operator-owned; no automatic secret distribution exists.
- No new public or admin endpoint is added. Startup diagnostics report cluster mode, node identity, backend and schema version, and whether shared coordination is active without secrets; lease and leader transitions log bounded classifications without payloads.
- The test harness binds loopback only and uses a disposable PostgreSQL schema; no real credential or database URL appears in committed fixtures, logs, or artifacts.

## 9. Documentation and operations

- `docs/configuration.md` and `rust/config.example.toml` document the `[cluster].mode` leaf, its restart-required classification, the operator-public and PostgreSQL prerequisites, and the failure modes for invalid combinations.
- `docs/deployment.md` documents the multi-node topology and operator-owned load balancer/TLS/WAF/DNS, shared versus per-node limits and permit partition overlap, database-time leases, config and secret replication duty, PostgreSQL HA/backup/PITR, task leadership, personal-upstream limitation, bounded cleanup, and node drain and rolling upgrade.
- The architecture deep dives document the coordination boundary and port selection, shared bucket/permit/visibility semantics, the task classification and fencing model, unchanged single-mode implementations, and the absence of runtime or transport ceiling change. `AGENTS.md` records cluster-mode and coordination conventions and keeps the SQLite gate statement.
- Startup and `eggpool check-config` diagnostics report cluster mode, node identity, backend and schema head, and shared coordination state without secrets or database URLs; lease and leadership transitions log bounded classifications.
- `.github/workflows/ci.yml` runs the new multi-instance, cluster-mode, and coordination PostgreSQL tests against the PostgreSQL 17 service; `scripts/validate_workflow_hygiene.py` passes all workflows.

## 10. Unresolved findings

| Severity | Finding | Disposition |
|---|---|---|
| low | The hosted CI PostgreSQL job authored for `public-production` M007 did not execute in this session; the new multi-instance, cluster-mode, and coordination tests ran on the local macOS arm64 host with PostgreSQL 17 over a Unix socket. | The local evidence is complete and no runtime defect is known. Follow-up is to observe the authored job on a hosted runner; no production behavior or compatibility claim depends on the unobserved run. |

No critical, high, or medium findings remain. The capacity-permit partition overlap is a documented ADR-0043 trade-off, not an unresolved defect, and no public serving envelope is claimed by this milestone.

## 11. Roadmap disposition

Milestone `public-production` M007 is closed. The implementation plan header is `implemented`, the roadmap milestone row is `closed` with this closure record as evidence, and the registry row and recently-closed table are updated.

`public-production` M009 remains blocked: its hard dependency on `public-production` M007 is satisfied, while its dependency on `public-production` M008 and its operational requirement for representative Linux hardware and a PostgreSQL service remain. `public-production` M010, `public-production` M011, and `public-production` M012 remain ready with their own evidence prerequisites unchanged.

## 12. Registry updates

- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md`: status changed from `ready` to `implemented`.
- `plans/subsystems/public-production-roadmap.md`: the hard-dependency edge and the `public-production` M009 dependency line now name only `public-production` M008; the milestone table row for `public-production` M007 is `closed` with this record and no blocker; the `public-production` M009 blocker names `public-production` M008 plus representative Linux hardware and PostgreSQL service.
- `plans/registry.md`: the public-production summary row records `public-production` M007 closed and removes multi-instance coordination from the remaining milestone list; the milestone row is `implemented` with this closure record; the `public-production` M009 blocked row no longer names `public-production` M007; the recently-closed table adds the `public-production` M007 entry.
- This closure record `plans/closure/public-production/007-status.md` is added with the observed local evidence and the unobserved hosted CI finding.
