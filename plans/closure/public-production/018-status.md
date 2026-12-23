# Public Production Milestone 018 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-18--shared-lease-backed-capacity-permits`

Repository baseline reviewed: `31b7111e6ad7cbbfb38ee4316b5f246f20177dca` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no migration or schema artifact changed.

Implementation commits or pull requests:

- Working-tree change set against `31b7111e6ad7cbbfb38ee4316b5f246f20177dca` — M018 implementation, tests, documentation, planning updates, and this closure record land together; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 018 is closed. Multi-mode admission now acquires, renews, releases, and cleans up shared, lease-backed PostgreSQL capacity permits for the closed `routing-policy-capacity` M003 `provider`, `provider_model`, and `account` cap vocabulary over the existing v88 `coordination_capacity_permits` and `coordination_leases` tables. The typed store acquires every applicable key all-or-nothing in canonical order under one short serializable transaction, joins active usage to the current unexpired node lease and fencing epoch, fences renewal and release by permit id, node id, node epoch, and live lease, and returns a bounded scalar cleanup count. The router calls it after the process-owned M003 local lease and probe check and before the existing shared hard-quota reservation and upstream submission. A full shared cap writes no permit, releases the local lease, and reuses the existing `capacity_exhausted` exclusion and reselect; a store or lease failure fails closed with the existing coordination error and no local fallback. Permit renewal runs every 10 seconds against a 30-second database-time expiry, and an already-admitted stream may drain under the bounded overlap while a failed renewal fences new attempts. Single mode and SQLite retain the process-owned `CapacityRegistry` and execute no shared capacity SQL.

The change set also adds bounded replay for PostgreSQL coordination transactions that abort with SQLSTATE 40001 or 40P01, because concurrent same-node coordination calls under `SERIALIZABLE` can lose an advisory-lock wait or conflict on the node-lease row. The replay re-runs BEGIN, isolation setup, leader fence, operation, execution-trace validation, recheck, and COMMIT with a fresh snapshot; it rechecks cancellation each attempt, bounds attempts at eight, and does not replay non-serialization failures or fall back locally.

No schema, migration, checksum, manifest version, configuration leaf, route, request or response body, public status, dependency, runtime flavour, transport ceiling, financial behaviour, or coordination service changed. The dead-code seam now has a production caller and its scoped `#[allow(dead_code)]` allowances are removed. Historical closures, including public-production M007 and `routing-policy-capacity` M003, are untouched; public-production M017 is superseded and public-production M009 remains blocked on its representative-hardware and PostgreSQL service condition.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The shared store acquires every applicable M003 cap key all-or-nothing in canonical order in one short transaction, joins active usage to the live node lease, fences renew and release by permit id, node id, node epoch, and fencing epoch, uses database-time expiry, and returns bounded scalar cleanup | `rust/src/db/domains/coordination.rs:728`, `rust/src/db/domains/coordination.rs:799`, `rust/src/db/domains/coordination.rs:936`, `rust/src/db/domains/coordination.rs:377`, `rust/src/db/domains/coordination.rs:288`, `rust/src/db/domains/coordination.rs:132`, `rust/src/coordination/postgres_tests.rs:222`, `rust/src/coordination/postgres_tests.rs:262`, `rust/src/coordination/postgres_tests.rs:290`, `rust/src/coordination/postgres_tests.rs:333`, `rust/src/coordination/postgres_tests.rs:455`, `rust/src/coordination/postgres_tests.rs:523`, `rust/src/coordination/postgres_tests.rs:606` | pass | The direct PostgreSQL fixture's child checks cover exact limits, database-time expiry, node-lease join, stale-epoch fencing, renewal and fail-closed behavior, bounded cleanup, input refusal, and non-collision with quota. |
| The dead-code seam has a production caller, its scoped allowances are removed, and strict Clippy passes | `rust/src/coordination/mod.rs:301`, `rust/src/coordination/mod.rs:787`, `rust/src/coordination/mod.rs:853`, `rust/src/coordination/mod.rs:912`, `rust/src/routing/router.rs:750`, `rust/src/routing/router.rs:933`, `rust/src/routing/claim.rs:256` | pass | No `#[allow(dead_code)]` or unused allowance remains under `rust/src/coordination/`; default and no-default strict Clippy exit 0. |
| An admitted request acquires, renews, and releases its shared permit set; a queued or refused request holds none; a full shared cap releases the local lease and follows the existing overflow/reselect; a database or lease failure fails closed; single mode and SQLite execute no shared capacity SQL; no database lock spans provider, stream, or file I/O | `rust/src/routing/router.rs:686`, `rust/src/routing/router.rs:750`, `rust/src/routing/router.rs:752`, `rust/src/routing/claim.rs:268`, `rust/src/routing/claim.rs:274`, `rust/src/coordinator/finite.rs:950`, `rust/src/coordinator/streaming/coordinator.rs:403`, `rust/tests/multi_instance.rs:2056`, `rust/tests/multi_instance.rs:2175`, `rust/tests/multi_instance.rs:2361`, `rust/tests/multi_instance.rs:2435`, `rust/tests/multi_instance.rs:2617`, `rust/tests/routing_capacity.rs:808` | pass | The production-path tests cover exact-limit contention, queued refusal, stream cancellation release, held-request renewal, database-outage fail-closed behavior, and the single-mode no-shared-SQL regression; the shared transaction closure contains only bounded SQL operations and is awaited before submission or stream work. |
| Two-node PostgreSQL production-path evidence proves fleet-wide safety and recovery with observable permit, lease, and arrival barriers and no fixed sleeps | `rust/tests/multi_instance.rs:2056`, `rust/tests/multi_instance.rs:2175`, `rust/tests/multi_instance.rs:2361`, `rust/tests/multi_instance.rs:2435`, `rust/tests/multi_instance.rs:2502`, `rust/tests/multi_instance.rs:2617`, `rust/src/coordination/postgres_tests.rs:288` | pass | All 20 ignored multi-instance tests pass on local disposable PostgreSQL 17.12, including the six new M018 tests; the tests synchronize on permit rows, node-lease expiry, loopback provider arrival gates, and bounded timeouts. |
| PostgreSQL coordination transactions replay at most eight times on serialization failure, re-running fence, cancellation, and trace validation each attempt and failing closed otherwise | `rust/src/db/connection.rs:462`, `rust/src/db/connection.rs:1497`, `rust/src/db/connection.rs:1576`, `rust/src/db/connection.rs:1728`, `rust/src/db/connection.rs:1761`, `rust/src/db/sql.rs:120`, `rust/src/db/sql.rs:1657`, `rust/src/db/domains/coordination.rs:753` | pass | SQLSTATE 40001 and 40P01 classify as the typed serialization failure; the external mapping remains `BackendBusy`/Busy. Every retry starts a new transaction and snapshot and re-runs BEGIN, isolation setup, leader fence, operation, trace validation, recheck, and COMMIT; the cancellation flag is checked before and after each attempt and rollback precedes replay. |
| No schema, migration, checksum, configuration leaf, route, body/status, runtime, transport ceiling, financial, or coordination-service change; SQL and driver access stay in `db/`; the M003 cap contract stays read-only; M007 closure is unchanged; M009 stays blocked; M017 is superseded | `rust/src/db/domains/coordination.rs:728`, `rust/src/db/domains/coordination.rs:753`, `rust/assets/db/postgres/088_coordination_tables.sql:14`, `rust/assets/db/postgres/088_coordination_tables.sql:72`, `plans/implementation/public-production/017-capacity-permit-production-wiring-corrective.md:3`, `plans/subsystems/public-production-roadmap.md:1237`, `plans/subsystems/public-production-roadmap.md:1238`, `architecture/deep-dive-database.md:328` | pass | The change set edits no migration, manifest, checksum, configuration, route, or request/response shape; `generate_postgres_schema.py --check` reports artifacts match; no historical closure record was edited. |
| Focused, full serial, strict Clippy, no-default, tooling, schema-generation, release-doc, and selected local PostgreSQL suites pass without a hosted-CI or representative-hardware claim | Section 4 below; `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md:560`, `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md:589` | pass | All commands in Section 4 exit 0; PostgreSQL evidence is from disposable local PostgreSQL 17.12 only. One initial combined `postgres_concurrency` run saw a transient timeout in its child worker; three focused reruns and a full 11-case rerun passed without a code change. |
| Documentation, `AGENTS.md`, changelog, roadmap, registry, and closure guard agree with the live multi-mode shared permit path and single-mode distinction | `AGENTS.md:145`, `CHANGELOG.md:12`, `docs/deployment.md:477`, `docs/deployment.md:532`, `docs/deployment.md:548`, `architecture/deep-dive-routing.md:150`, `architecture/deep-dive-database.md:328`, `architecture/deep-dive-deployment.md:55`, `tests/tooling/test_closure_record_citations.py:36` | pass | The docs change no runtime claim, schema, configuration leaf, or public figure; release-document validation and the full tooling suite pass. |

## 3. Production implementation evidence

- `rust/src/db/domains/coordination.rs` owns the typed capacity store. `CapacityAcquireKey`, `CapacityPermitRecord`, and `CapacityAcquireOutcome` carry only cap kind, canonical key, slot count, limit, permit id, node epoch, and database-time expiry. `acquire_capacity_permits` sorts keys by `capacity_kind_rank` then canonical key, reads `database_now`, calls `ensure_node_lease_tx`, takes one transaction-scoped advisory lock per key as `eggpool:capacity:{kind}:{key}`, runs the bounded stale-permit delete, counts active usage through the current live node lease and matching fencing epoch, checks every limit, inserts all permit rows or none, and returns the committed set. `release_capacity_permits` deletes by permit id, node id, and node epoch; `renew_capacity_permits` updates expiry only while the permit epoch and live node lease match and returns lease lost on zero changes; `prune_expired` includes the bounded capacity cleanup and returns the scalar removed count. Invalid cap input is refused through `CoordinationStoreError::Invalid`.
- `rust/src/coordination/mod.rs` owns the in-process permit lifecycle. `CAPACITY_PERMIT_TTL_SECONDS` is 30 seconds and `CAPACITY_PERMIT_RENEW_SECONDS` is 10 seconds. `SharedCoordination::acquire_capacity_permits` validates and deduplicates the applicable keys through `capacity_acquire_keys`, calls the typed store, and returns `SharedCapacityPermits`. The permit set owns a renewal task, an idempotent release, a lease-lost flag, a captured Tokio runtime handle for best-effort release without a current runtime, and per-permit identity; a failed renewal sets lease lost. The former dead-code permit seam and its allowances are replaced by the production guard.
- `rust/src/routing/router.rs` wires shared capacity into selection. After the local `routing-policy-capacity` M003 lease and probe check, it builds the applicable permit policies with `capacity_acquire_keys` and calls `SharedCoordination::acquire_capacity_permits` before the shared hard-quota reservation. `Ok(None)` releases the probe and local lease, records the existing `capacity_exhausted` exclusion, and continues selection; an error releases the same local ownership and returns `ClaimError::CoordinationUnavailable`; a quota failure drops the shared permit guard; the accepted claim carries the permit set through `SelectionClaim::with_shared_capacity`.
- `rust/src/routing/claim.rs`, `rust/src/coordinator/finite.rs`, and `rust/src/coordinator/streaming/coordinator.rs` attach the permit guard to the claimed request, expose `capacity_lease_lost`, release it on every terminal rollback or claim transition, and roll back the claim with the existing coordination error before another upstream attempt when renewal has fenced the permit.
- `rust/src/db/connection.rs` adds `SERIALIZATION_RETRY_ATTEMPTS = 8`, `Database::sql_coordination_transaction_by_name`, and the private retry runner. The operation catalog still validates the operation id and the coordination entry accepts only an `AtomicCommand` with `SerializedTransaction`; all 23 coordination operations in `rust/src/db/domains/coordination.rs` call the retrying entry. Existing `sql_transaction_by_name` and `sql_transaction` callers stay single-attempt through the FnOnce wrapper.
- `rust/tests/multi_instance.rs` extends the two-node harness with account-policy seeding, live permit-row and expiry inspection, provider stream holding, and status capacity parsing, and adds the six M018 production-path tests. `rust/tests/routing_capacity.rs` adds the single-mode regression proving the SQLite claim path creates and reads no `coordination_%` table. `rust/src/coordination/postgres_tests.rs` extends the direct PostgreSQL fixture with the eight capacity-permit checks and the child-process fixture.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-full.XXXX)
XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_capacity -- --test-threads=1
uv sync --locked
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/generate_postgres_schema.py --check
uv run python scripts/validate_release_docs.py
git diff --check
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-local-postgres-17.12> cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-local-postgres-17.12> cargo test --manifest-path rust/Cargo.toml --test multi_instance queued_capacity_request_holds_no_shared_permit_and_expires_without_submission -- --ignored --exact --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-local-postgres-17.12> cargo test --manifest-path rust/Cargo.toml --lib coordination::postgres_tests::postgres_coordination_fixture_uses_a_disposable_schema -- --ignored --exact --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-local-postgres-17.12> cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --ignored --test-threads=1 --skip postgres_migrations_case_worker --skip postgres_migrations_case_cleanup
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-local-postgres-17.12> cargo test --manifest-path rust/Cargo.toml --test postgres_configuration -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-local-postgres-17.12> cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --ignored --test-threads=1 --skip postgres_schema_manifest_case_worker --skip postgres_schema_manifest_case_cleanup
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-local-postgres-17.12> cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-local-postgres-17.12> cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --ignored --test-threads=1 --skip postgres_contract_case_worker
```

### Results

- Formatting, strict Clippy in both profiles, and the no-default check and Clippy: exit 0.
- Full serial workspace suite: 138 test binaries; 2,228 passed, 0 failed, 56 ignored. The ignored set includes the 20 multi-instance PostgreSQL tests, the selected PostgreSQL URL-gated helpers, and the existing manual/schema-regeneration helpers; no test was suppressed or removed.
- Focused single-mode `routing_capacity` target: 11 passed, 0 failed.
- Direct PostgreSQL coordination fixture: 1 parent test passed and its child process ran all direct capacity-permit checks, including exact limits, database-time expiry, node-lease join, stale-epoch fencing, renewal and fail-closed behavior, bounded cleanup, invalid input refusal, and quota non-collision.
- Full ignored `multi_instance` suite: 20 passed, 0 failed, 0 ignored, finished in 105.40s; the six M018 tests cover shared permit contention across nodes, the locally queued request with no shared permit and wait-budget expiry, stream cancellation release, held-request renewal, killed-node lease expiry with survivor admission, and database-outage fail-closed behavior. The queued test also passed six consecutive focused runs after the serialization replay fix.
- Selected PostgreSQL suites: `postgres_migrations` 7 passed (3 filtered child helpers), `postgres_configuration` 3 passed, `schema_manifest_postgres` 2 passed (2 filtered child helpers), `persistence_contract` 1 passed (12 filtered cases). `postgres_concurrency` passed 11 of 11 in the rerun (1 filtered child worker). One initial combined run saw `postgres_concurrency_budget_hold_release` fail in its child worker at `rust/tests/postgres_concurrency.rs:646` with a bounded-wait timeout for cancelled-publication claim release; three focused reruns of that test and the full 11-case rerun passed without a code change.
- Tooling and docs: `uv sync --locked` resolved 10 packages and checked 9; `ruff format --check` reported 125 files already formatted; `ruff check` reported all checks passed; `pyright scripts/` reported 0 errors, 0 warnings; the tooling suite reported 638 passed and 1 skipped in 163.16s; `generate_postgres_schema.py --check` reported the PostgreSQL schema artifacts match generated output; `validate_release_docs.py` passed over 7 documents for version 0.8.3 and the three release targets; `git diff --check` exited 0.
- Environment scope: PostgreSQL evidence is from the selected disposable local PostgreSQL 17.12 server only. No hosted-CI run or representative-Linux-hardware result is claimed.

## 5. Invariant review

- The deployment-wide concurrency cap is not multiplied across nodes: every applicable M003 key acquires one shared permit set in one transaction, all-or-nothing, in canonical key order, before upstream submission.
- Active shared usage joins `coordination_capacity_permits` to the current unexpired node lease with matching `node_epoch = fencing_epoch`, so a killed or expired node's permits stop counting even before cleanup, and an old epoch can neither renew nor free a new holder's permit.
- The shared store uses database time for expiry, keeps transactions and advisory locks short, and holds no database transaction or row lock across provider, stream, or file I/O. The process-owned `CapacityRegistry`, its queue, wait budget, overflow/reselect, and metrics remain M003-owned and unchanged.
- A full shared cap writes no permit, drops the local M003 lease and probe, records the existing `capacity_exhausted` exclusion, and reselects; no shared queue, new refusal body, new cap kind, or routing score is introduced.
- A store or lease failure fails closed through the existing coordination error and submits no upstream attempt; it never falls back to node-local capacity state. An already-admitted stream may drain under the bounded-overlap behavior; a failed renewal sets lease lost and the finite/streaming coordinators roll back the claim before a new attempt.
- Release is idempotent and best effort on terminal paths; database-time expiry and bounded cleanup are the backstop. Permit guards captured at construction release when dropped, including when no current Tokio runtime exists.
- The serialization replay bound is eight attempts; every attempt starts a fresh transaction and snapshot and re-runs the isolation setup, leader fence, operation, execution-trace validation, recheck, and COMMIT. Cancellation is checked before and after each attempt, rollback precedes replay, and non-serialization errors are returned without retry. The external error mapping keeps the previous `BackendBusy`/Busy behavior.
- The single-mode and SQLite paths retain the process-owned registry and execute no shared capacity SQL; the single-mode regression tests this directly. Public-production M007, `routing-policy-capacity` M003, and public-production M013 through M016 closures are untouched; M017 is superseded and M009 remains blocked.

## 6. Failure and recovery review

- Contended shared acquisition serializes in the database transaction; a serializable conflict or advisory-lock wait causes a fresh transaction replay at most eight times, and a persistent failure fails closed through the existing coordination error. Tests synchronize on permit rows, node-lease expiry, provider arrival gates, and bounded timeouts, not fixed sleeps.
- A killed node's permit rows remain until cleanup but stop counting as soon as its node lease expires because active usage joins the live lease; the surviving node's later acquisition sees the freed slots. A stale node's late renewal and release verify permit id, node id, node epoch, and live lease and change zero rows.
- A cancelled stream or terminal request releases its permit through the claim's guard; a dropped guard schedules best-effort deletion using its captured runtime handle; if deletion cannot run, database-time expiry and bounded cleanup recover the slots. A renewal task failure sets the lease-lost flag, and finite and streaming coordinators roll back the claim before a new upstream attempt.
- A database outage during new admission fails closed without a local fallback and without submission, as the multi-instance outage test proves. An already-admitted stream's bounded overlap is unchanged. Cleanup is bounded to a fixed batch and returns a scalar count; invalid cap input is refused.
- No duplicate delivery or idempotency contract changes; the new permit set is tied to one admitted claim and has one terminal release path. No database lock spans provider, stream, or file I/O.

## 7. Migration and compatibility review

No schema migration, checksum, schema manifest version, or database baseline changed. The existing PostgreSQL-only v88 `coordination_capacity_permits` and `coordination_leases` tables and indexes are reused; SQLite head v90 and PostgreSQL head v91 remain unchanged, and the schema-generation check reports generated artifacts match. No configuration leaf, route, request/response shape, status code, dependency, runtime flavour, transport ceiling, financial behaviour, or coordination service changed.

Single mode and SQLite remain source- and behaviour-compatible: they keep the process-owned `CapacityRegistry`, the M003 cap vocabulary, queue/wait/overflow behavior, and metrics, and execute no shared capacity SQL. Multi mode keeps the existing operator-public, PostgreSQL, and compiled-`postgres` gate; existing shared hard-quota, admission-fairness, throttle, and node-lease behavior is unchanged. The PostgreSQL serialization classification is typed internally while external mappings remain `BackendBusy`/Busy. Public-production M017 is superseded with no implementation; public-production M009 remains blocked; historical closure records and applied migrations are immutable.

## 8. Security review

- The shared permit SQL remains behind the typed `rust/src/db/domains/coordination.rs` boundary; no production module outside `db/` embeds SQL or imports a database driver. The persistence-boundary guard's allowance stays empty.
- No new authentication path, public route, privilege, stored secret, token, prompt, raw body, or response field is added. Capacity rows carry only cap kind, canonical key, node id, epoch, slot count, and timestamps; they contain no principal identity, credential, prompt, body, or raw request data.
- Cap keys are constructed from the closed provider, provider-model, and account vocabulary and are never caller-supplied arbitrary keys. Diagnostics log only the typed coordination error and never a database URL, credential, prompt, raw body, or server error text; database error details remain SQLSTATE/constraint classifications.
- Advisory locks are transaction-scoped and bounded by the short typed operation; permit acquisition, renewal, and cleanup retain bounded batch and attempt limits, so a hot conflict or invalid input cannot create an unbounded loop or resource leak.
- No audit, CSRF, browser-session, or operator authorization behavior changed. Doc and changelog edits are documentation only and secret-free.

## 9. Documentation and operations

- `docs/deployment.md` now describes multi-mode shared permit enforcement, the canonical all-or-nothing acquisition, lease join, 10-second renewal against 30-second database-time expiry, bounded overlap, fail-closed behavior, bounded cleanup, the unchanged single-mode/SQLite registry, and the no-shared-queue and no-transport-ceiling boundaries.
- `architecture/deep-dive-routing.md`, `architecture/deep-dive-database.md`, and `architecture/deep-dive-deployment.md` describe the production shared permit path, the v88 lease join, the typed database boundary, and the single/multi distinction. `AGENTS.md` replaces the process-owned-only cap convention with the actual rule; `CHANGELOG.md` adds one `[Unreleased]` operator-visible entry without changing released sections.
- `plans/subsystems/public-production-roadmap.md` records M017's supersession, M018's registration and closure, and M009's blocked status. `plans/registry.md` records M018 implemented and closed through this record. `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md` moves from ready to implemented. `tests/tooling/test_closure_record_citations.py` covers this record so the template shape, repository-resolvable citations, result/severity vocabulary, unresolved-finding, and open-corrective-plan checks apply.
- `validate_release_docs.py` passes over 7 documents; the full tooling suite passes 638 tests with 1 skipped; no operator command or configuration leaf changed. The operator recovery guidance remains database-time expiry plus bounded cleanup, with lease expiry fencing membership and already-admitted streams draining under bounded overlap.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Hosted GitHub Actions and a hosted PostgreSQL runner were not executed, and representative Linux hardware was not used; M009 remains blocked on that evidence. | A hosted-runner-specific or representative-hardware timing or environment failure would not be observed in this local session. | Run the hosted workflow and representative-hardware M009 qualification when the environment is available; the local disposable PostgreSQL 17.12 runs and tooling guards remain the evidence for this closure. |
| low | One initial combined selected-suite run saw a bounded-wait timeout in `postgres_concurrency_budget_hold_release` at `rust/tests/postgres_concurrency.rs:646`; three focused reruns and the full 11-case rerun then passed without a code change, and the fixture configures no shared coordination handle. | A timing-sensitive existing concurrency case may rarely flake under load. | Rerun the focused case when modifying publication cancellation or PostgreSQL timing code; if it recurs, investigate the existing publication cancellation test independently of M018. |

No critical, high, or medium finding is open. M007's historical closure and `routing-policy-capacity` M003's closure remain unchanged; M017's superseded record and M009's blocked record remain as recorded.

## 11. Roadmap disposition

Milestone closed. Multi-mode shared lease-backed capacity permits are implemented, tested, documented, and wired into the production admission path; public-production M017 is superseded and contributes no implementation; public-production M009 remains blocked on its representative-hardware and PostgreSQL service condition; `routing-policy-capacity` M003 remains closed and its cap contract is consumed read-only. No legacy qualification or unmeasured capacity claim was added.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md` status `ready` → `implemented`.
- `plans/subsystems/public-production-roadmap.md` milestone table row `public-production M018` status `ready` → `closed` with this record linked, and a closure note added.
- `plans/registry.md` Public production active row, its capped-milestone list, and the public-production M018 row record M018 implemented and closed through `plans/closure/public-production/018-status.md`.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS` so the shape, citation, vocabulary, unresolved-finding, and open-corrective-plan checks cover it.
