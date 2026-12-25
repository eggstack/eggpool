# Public Production Milestone 023 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/023-postgresql-shared-coordination-lock-ordering-and-concurrency-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-23--postgresql-shared-coordination-lock-ordering-and-concurrency-corrective`

Repository baseline reviewed: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `d61f67aed6958c85000dbabf0c2b41be1279fa72` — PostgreSQL shared-coordination session advisory lock ordering before `BEGIN`, centralized lock keys, transaction-guard session lock lifecycle and cleanup, the concurrent PostgreSQL regression test, gating/CI registration, documentation and planning updates, representative-host requalification evidence, and this closure record land together; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 023 is closed. The first complete representative `public-production` M009 matrix recorded all correctness audits passing while its raw PostgreSQL multi-instance load cells returned mostly `503` responses with body `Authentication service unavailable.` The failure traced to `rust/src/db/connection.rs` starting every shared-coordination transaction with `SET TRANSACTION ISOLATION LEVEL SERIALIZABLE` and `rust/src/db/domains/coordination.rs` running `database_now()` before `pg_advisory_xact_lock`; under concurrent load, waiters fixed their serializable snapshot before the advisory-lock wait, conflicted with the lock holder's node-lease and coordination updates, and exhausted the bounded eight serialization replay attempts as `CoordinationError::Database`. The corrective centralizes every coordination operation's exact lock-key set in `rust/src/db/domains/coordination.rs`, sorts and deduplicates the keys, acquires PostgreSQL session advisory locks before `BEGIN` so the serializable snapshot starts after the lock wait, retains the existing in-transaction advisory calls as reentrant defense, and releases session locks in reverse order on commit, rollback, operation error, cancellation, or guard drop; any partial-acquire or unlock failure discards the pooled lease. Serializable isolation, trace validation, lease/fencing semantics, quota and permit accounting, and fail-closed behavior are preserved. The new ignored concurrent PostgreSQL regression failed 32 of 64 callers on baseline with `shared coordination storage is unavailable` and passes after the fix in 0.77 s while covering authentication throttling, fairness buckets, raw-body reservations, capacity permits, hard quota, leader acquisition, wrong-epoch cleanup, lock inventory, and cancellation behind a held session lock. The full serial Rust suite passes 2,234 tests with 0 failures and 61 ignored across 139 test binaries; format, strict Clippy, no-default check/Clippy, local PostgreSQL concurrency/read-compatibility runs, tooling checks, and the gating test pass. On the corrected release binary (77,986,392 bytes, SHA-256 `5ca697214a45d005d0d08c905f1a5cabfb8bb3a043042adcc7fd21e033f7b35e`), the Linux M020 paced-stream reproduction and all 51 M009 matrix cells were rerun: both M020 runs converged with 1,024 HTTP 200 at 1,024 and 1,024 HTTP 200 plus one transport error at 1,025, and all 51 matrix cells passed disposition and correctness audits. The raw matrix load cells still record measured degradation at higher concurrency — including PostgreSQL single-instance 500 responses and pool waits at 1,024, and PostgreSQL multi-instance 503/500/transport outcomes and long pool waits from paced 64-client fleets through 1,024-client cells — so no zero-error capacity envelope is claimed; the measured limits are recorded honestly in the M009 evidence index and closure. No schema, migration, manifest, configuration leaf, protocol, HTTP DTO/route/status, dependency, runtime flavour, transport ceiling, or financial behavior changed; the historical closure records of M006, M007, M013, M014, and M018 remain immutable, and M021/M022 scopes remain unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Centralize coordination lock keys and pass each operation's exact lock set before `BEGIN` | `rust/src/db/domains/coordination.rs`, `rust/src/db/connection.rs` | pass | Node, fairness, raw-body, quota, capacity, leader, registration/login throttles and node-lease coverage have centralized key helpers; every `sql_coordination_transaction_by_name` call supplies its exact pre-lock key set, including node coverage for `grow_raw_body` and all applicable capacity/quota keys. Keys are sorted and deduplicated before acquisition. |
| Acquire session advisory locks before the serializable transaction while preserving isolation, trace validation, and existing in-transaction locks | `rust/src/db/connection.rs`, `rust/src/db/domains/coordination.rs` | pass | PostgreSQL acquires `pg_advisory_lock(hashtextextended(?1, 0))` in autocommit before `BEGIN`, retains `SET TRANSACTION ISOLATION LEVEL SERIALIZABLE`, trace validation, and the existing in-transaction advisory calls as reentrant defense (including composable `consume_token_rate` in the READ COMMITTED publication transaction). Bounded serialization replay retains the held session locks. |
| Release session locks on every exit path and discard the lease on partial-acquire or unlock failure | `rust/src/db/connection.rs` | pass | The transaction guard tracks the held key list, checks cancellation before and after blocking acquisition, unlocks in reverse order with `pg_advisory_unlock`, treats a false result or error as failure, rolls back an open transaction then releases locks on drop, and discards the pooled connection when cleanup fails so no lock-bearing connection returns to the pool. |
| Reproduce the baseline failure and cover the concurrent coordination paths deterministically | `rust/src/coordination/postgres_tests.rs`, `plans/implementation/public-production/023-postgresql-shared-coordination-lock-ordering-and-concurrency-corrective.md` | pass | The ignored parent/child test uses 64 callers across two `SharedCoordination` nodes with independent 16-connection pools and observable fixture boundaries. On baseline it failed 32/64 with `shared coordination storage is unavailable`; after the fix it passes in 0.77 s, covering token throttling, fairness buckets, 64 raw-body reservations, capacity limit 32 (exactly 32 permitted and 32 refused), quota capacity 110 with ten-token requests (exactly 10 permitted and 54 refused), concurrent leader acquisition (exactly 32 same-epoch grants on the winning node and 32 refusals on the other), wrong-epoch renewal cleanup and immediate reacquisition, cancellation behind a held admin session lock observing wait then abort, no leaked leader row, and zero residual advisory locks in `pg_locks`. |
| Preserve leases, fencing, quotas, permits, throttles, fail-closed behavior, and single-mode/SQLite paths | `rust/src/db/domains/coordination.rs`, `rust/src/db/connection.rs`, `rust/tests/` | pass | Single-mode and SQLite continue using the process-local path; shared PostgreSQL operations keep the same serializable transaction outcomes, lease expiry, fencing epochs, quota/permit accounting, and fail-closed error mapping. No cache, SQLite fallback, or retry-backoff-only mitigation was added. |
| Register the new PostgreSQL test in gating and CI without changing production CI shape | `tests/tooling/test_postgres_test_gating.py`, `.github/workflows/ci.yml` | pass | The gating test registers the parent and helper, asserts ignored exact invocation with the helper skipped, and the CI job invokes the new parent with `--ignored --exact --test-threads=1 --skip postgres_coordination_concurrent_admission_child`. Focused gating tests: 5 passed. |
| No schema, migration, configuration, protocol, route, dependency, ceiling, financial, or M021/M022 scope change; historical closures immutable | `git diff` against `d61f67aed6958c85000dbabf0c2b41be1279fa72` | pass | Changes are confined to coordination transaction locking/cleanup, coordination lock-key ownership, the new Rust test, gating/CI registration, docs, planning, and evidence records; schema heads remain v90/v91; `scripts/qualification_sbc.py` is untouched, and historical closure files are unchanged. |
| Representative-host requalification runs M020 reproduction and all 51 M009 matrix cells on the corrected binary with truthful raw reporting | `artifacts/qualification/public-production-m020/`, `artifacts/qualification/public-production-m009/`, `plans/closure/public-production/009-status.md` | pass | Final Linux binary `5ca697214a45d005d0d08c905f1a5cabfb8bb3a043042adcc7fd21e033f7b35e` (77,986,392 bytes) produced M020 runs with 1,024 HTTP 200 at 1,024 and 1,024 HTTP 200 plus one `transport_error` at 1,025, both converged at 0.526 s/2.563 s with 744/750 capacity waits and zero abandoned registrations; the final M009 matrix selected and passed all 51 cells with all 447 applicable correctness audits passing and 216 expected `not_run` single-mode-only audits. Raw load cells record remaining PostgreSQL 500/503/transport outcomes and pool waits rather than a zero-error claim. |
| Verification gates pass | Section 4 below | pass | Format, strict Clippy, no-default check/Clippy, full serial Rust workspace suite, local disposable PostgreSQL fixture/concurrency/read-compatibility runs, tooling focused tests, ruff, pyright, release-doc validation, and diff checks are recorded with exact commands and counts in Section 4. |
| Documentation, plan, closure, roadmap, registry, and guard agree | `AGENTS.md`, `architecture/deep-dive-database.md`, `architecture/deep-dive-request-lifecycle.md`, `docs/deployment.md`, `plans/registry.md`, `plans/subsystems/public-production-roadmap.md`, `tests/tooling/test_closure_record_citations.py` | pass | Architecture guidance records the pre-snapshot session-lock rule and cleanup contract; deployment guidance states shared coordination serialization and measured limits; the plan declares `implemented`; the roadmap and registry record M023 closed and link this record; this record is registered in the closure citation guard. |

## 3. Production implementation evidence

- `rust/src/db/domains/coordination.rs`: adds centralized lock-key helpers for node, fairness, raw-body, quota, capacity, leader, registration-throttle, and login/personal-token throttle keys; every shared-coordination operation passes its exact lock set to `sql_coordination_transaction_by_name`; retained in-transaction `pg_advisory_xact_lock` calls and existing lease/fencing/quota SQL stay semantically unchanged.
- `rust/src/db/connection.rs`: `sql_coordination_transaction_by_name` accepts the lock-key list, sorts and deduplicates it, and passes it through `sql_with_checked_transaction_retry`; the PostgreSQL transaction guard acquires session advisory locks in autocommit before `BEGIN`, keeps them across bounded serialization replay attempts, retains the existing `SET TRANSACTION ISOLATION LEVEL SERIALIZABLE` setup and trace validation, releases in reverse order after commit/rollback or guard drop, honors cancellation before and after acquisition, and discards the pooled lease on any partial-acquire cleanup or unlock failure. Non-coordination transaction callers pass an empty lock list.
- `rust/src/coordination/postgres_tests.rs`: adds the ignored `postgres_coordination_concurrent_admission_remains_available` parent and `postgres_coordination_concurrent_admission_child` helper covering the concurrent authentication/fairness/raw-body/capacity/quota/leader/cleanup/cancellation/lock-inventory phases with disposable-schema isolation and bounded observable waits.
- `tests/tooling/test_postgres_test_gating.py` and `.github/workflows/ci.yml`: register and invoke the new ignored PostgreSQL parent with its helper skipped.
- Documentation and planning updates: `AGENTS.md` records the pre-`BEGIN` sorted session advisory lock convention; `architecture/deep-dive-database.md` describes the lock ordering, reentrant in-transaction locks, reverse unlock, discard semantics, bounded replay, and failed rollback/session unlock discard contract; `architecture/deep-dive-request-lifecycle.md` states the fairness/shared-coordination boundary; `docs/deployment.md` records the coordination behavior and measured qualification limits; the roadmap, registry, evidence indexes, and this closure record record the corrective and requalification.

Not implemented by this milestone: transaction isolation downgrade, removal of advisory locks, retry-backoff-only mitigation, schema/index or table changes, configuration leaves, protocol/DTO/route/status changes, provider transport, pool size/default, runtime flavour or transport-ceiling changes, financial/settlement changes, and any new capacity guarantee. Coordination remains serialized by its shared keys, and residual high-concurrency pool/coordination degradation is recorded as a measured binding limit under `public-production` M009.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-local-postgresql-url> cargo test --manifest-path rust/Cargo.toml --lib coordination::postgres_tests::postgres_coordination_fixture_uses_a_disposable_schema -- --ignored --exact --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-local-postgresql-url> cargo test --manifest-path rust/Cargo.toml --lib coordination::postgres_tests::postgres_coordination_concurrent_admission_remains_available -- --ignored --exact --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-local-postgresql-url> cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-local-postgresql-url> cargo test --manifest-path rust/Cargo.toml --test postgres_read_compatibility -- --ignored --test-threads=1 --skip postgres_read_compat_case_worker
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/test_postgres_test_gating.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Representative-host requalification commands (sanitized; run from the Linux repository root with a placeholder report path, loopback fixtures, and the disposable local PostgreSQL URL supplied only through the environment):

```bash
ulimit -n 65535
python3 scripts/qualification_public_scale.py --m008-reproduction --binary rust/target/release/eggpool --stabilization-seconds 30 --output <reproduction-report-path>
EGGPOOL_QUALIFICATION_DATABASE_URL=<ephemeral-disposable-local-postgresql-url> python3 scripts/qualification_public_scale.py --run-matrix --binary rust/target/release/eggpool --output <matrix-report-path>
```

### Results

- `cargo fmt --all -- --check`: pass.
- Strict Clippy (default and no-default) and no-default `cargo check`: pass.
- Full serial Rust workspace suite: pass; 139 test binaries all reported `ok`, aggregate 2,234 passed, 0 failed, 61 ignored; no `FAILED` or panic.
- Local disposable PostgreSQL 17.12 focused tests (URL supplied only through `EGGPOOL_TEST_POSTGRES_URL`): coordination disposable-schema fixture 1 passed in 0.50 s; concurrent admission parent 1 passed in 0.77 s (baseline 32/64 failed before the fix); `postgres_concurrency` ignored parents 12 passed, 0 failed, 1 filtered helper, 3.63 s including `crash_split_release`; `postgres_read_compatibility` ignored parent 1 passed, 0 failed, 2 filtered, 0.32 s.
- `uv run ruff format --check scripts/ tests/tooling/`: 126 files already formatted; `uv run ruff check scripts/ tests/tooling/`: all checks passed; `uv run pyright scripts/`: 0 errors, 0 warnings.
- PostgreSQL gating test: 5 passed.
- Locked Linux release build: `rust/target/release/eggpool`, 77,986,392 bytes, SHA-256 `5ca697214a45d005d0d08c905f1a5cabfb8bb3a043042adcc7fd21e033f7b35e`; fixture SHA-256 values `sqlite_single` `2924166a09f45f24f0e512a1648ddcecdab51003e40d62798e8e7e9b8295dbad`, `postgres_single` `91ced9f3b9deb754a40346fffddcbe608894a97b2c6862b622aa8e4fa964c289`, `postgres_multi` `fed4ab955f68c0c5ab94e6adf12af7b5bc0cd8f83b42693c34f0ee8bf88b4510`.
- Linux M020 reproduction: `run_status: pass`, `all_passed: true`, `all_converged: true`; at 1,024: status `{"200": 1024}`, errors 0, convergence 0.526 s, capacity waits 0→744, abandoned registrations 0, p50/p95/p99 `1706.663/2085.315/2151.749` ms, rps 410.361, TTFT p95 1468.58 ms; at 1,025: status `{"200": 1024, "none": 1}`, errors 1 `transport_error`, convergence 2.563 s, capacity waits 0→750, abandoned registrations 0, p50/p95/p99 `5995.917/6967.425/7432.536` ms, rps 117.766, TTFT p95 5546.278 ms.
- Linux final 51-cell M009 matrix: `selected_cell_count: 51`, `passed_cell_count: 51`, failed/blocked/not_run 0, `stopped_early: false`; correctness audits 447 pass and 216 expected `not_run` single-mode/single-tenant audits; raw load-cell degradation and scenario results are recorded in `plans/closure/public-production/009-status.md` and the M009 evidence index. The matrix is the M009 closure evidence; this record uses it only to confirm the multi-instance coordination retry-storm failure was removed and no correctness regression was introduced.
- Full tooling suite (`uv run pytest tests/tooling/ -q --tb=short --maxfail=1`): 686 passed, 1 skipped; `uv run python scripts/validate_release_docs.py`: pass; `git diff --check`: pass.

## 5. Invariant review

- **Serializable isolation retained:** every shared-coordination transaction still uses `SERIALIZABLE` and trace validation; no blanket isolation reduction or transaction bypass was added.
- **Stable lock order:** each operation's key set is sorted and deduplicated before session acquisition, so overlapping sets acquire in the same order and cannot deadlock; session advisory locks share PostgreSQL's advisory-lock namespace and reentrant semantics with the retained in-transaction locks.
- **Fresh snapshot after wait:** acquiring the session lock in autocommit before `BEGIN` prevents a waiter from fixing its serializable snapshot before the current holder's node-lease and coordination updates are committed.
- **Lock cleanup and lease hygiene:** every exit path releases locks in reverse order; cancellation before/during/after wait, panic/drop, rollback, and operation error are covered; partial-acquire cleanup or unlock failure discards the pooled connection rather than returning a lock-bearing lease.
- **Fail-closed and fencing semantics:** lease expiry, fencing epochs, quotas, capacity permits, throttles, and error mapping stay unchanged; a database or lease failure still fails closed with no local fallback.
- **No scope or compatibility change:** no schema, migration, checksum, manifest, configuration leaf, protocol/DTO, route, status, dependency, runtime flavour, transport ceiling, or financial change; historical closure records and accepted ADRs are unchanged; M021 and M022 keep their closed scopes.
- **Secret-free and bounded evidence:** the new test uses a disposable local PostgreSQL database/schema and reads its URL only from `EGGPOOL_TEST_POSTGRES_URL`; reports and docs contain no DSN, credential, token, prompt, body, raw endpoint, raw address, account, or provider payload; waits synchronize on observable DB/fixture state with bounded timeouts and no fixed-sleep correctness checks.

## 6. Failure and recovery review

- **Lock contention:** a waiter blocks on the session advisory lock outside any transaction; no serializable snapshot is fixed during the wait, and identical sorted key order prevents deadlock across overlapping sets.
- **Serialization retry:** if a non-lock concurrent write still returns SQLSTATE 40001, the transaction rolls back and replays with a fresh snapshot while the transaction guard continues holding the session lock set across the bounded replay attempts.
- **Cancellation while waiting or running:** the guard observes cancellation before `BEGIN` after a blocking acquisition and releases or discards the lease; the regression test holds the admin session lock on a single-connection pool, observes the waiter waiting, aborts it, verifies the lock releases, and verifies no leader row or advisory lock remains.
- **Wrong-epoch leader renewal:** the error path rolls back and discards the connection/lease cleanly; the test verifies an immediate reacquisition succeeds and no residual locks remain.
- **Partial acquisition and unlock failure:** acquired keys are unlocked in reverse order; if cleanup fails, the lease is discarded rather than reused; guard drop rolls back any open transaction then releases locks.
- **Database outage or backend failure:** lock acquisition/unlock errors map through the existing closed/backend failure paths and preserve fail-closed behavior; no local/SQLite fallback is introduced.
- **Residual high-concurrency degradation:** coordination serialization and PostgreSQL pool waits still bound throughput at higher concurrency on the representative host; the final matrix records raw 500/503/transport outcomes and long pool waits rather than zero-error success. Operators size from the measured limits, and any throughput, pool, or coordination improvement requires a separate evidence-backed plan under the existing ADR process.

## 7. Migration and compatibility review

No schema migration, baseline, checksum, manifest, configuration leaf, route, protocol, dependency, or stored data changed; SQLite head v90 and PostgreSQL head v91 remain. PostgreSQL session advisory locks are held on the pooled connection outside the transaction and are always released or the connection discarded before reuse; pool sizing and TLS/socket behavior are unchanged. Operation names and trace validation stay the same, and the internal transaction helper signature adds only the lock-key list while non-coordination callers pass an empty list. Rollback removes the session lock ordering, lock-key passing, cleanup guard, test, docs, and evidence changes with no persistent-data consequence.

## 8. Security review

- No authentication, authorization, public route, CSRF, audit, or disclosure behavior changed.
- Session lock keys are derived only from existing bounded coordination identifiers (node id, task kind, account/quota/capacity keys, throttle kind) and passed as parameter bindings; they are not interpolated into SQL and are not projected into responses, logs, or evidence.
- Discarding a connection on partial-acquire or unlock failure prevents cross-request lock inheritance through pooled connections; cancellation and panic paths clean up or discard.
- The new PostgreSQL test reads its URL only from the environment and uses an isolated disposable schema/database; no DSN, credential, token, prompt, body, raw endpoint, raw address, upstream account, or provider payload is stored or printed by this milestone, and `scripts/qualification_sbc.py` remains untouched.
- No secret-handling or authorization path is relaxable by client input; the corrective remains operator-run, non-shipping, and fail-closed.

## 9. Documentation and operations

- `AGENTS.md` adds the shared-coordination convention: sorted/deduplicated PostgreSQL session advisory locks before `BEGIN`, snapshot after the lock wait, retained in-transaction locks, reverse-order unlock, and lease discard on partial-acquire or unlock failure.
- `architecture/deep-dive-database.md` and `architecture/deep-dive-request-lifecycle.md` record the ordering, reentrant lock defense, cleanup/failure contract, and the link to the M009 measured evidence.
- `docs/deployment.md` records multi-mode coordination serialization, session-lock ordering, fail-closed lease behavior, and the measured qualification boundary without turning it into a capacity guarantee.
- `plans/implementation/public-production/023-postgresql-shared-coordination-lock-ordering-and-concurrency-corrective.md` is `implemented`; the roadmap adds the M023 body, dependency/status rows, and measured-risk/closure updates; the registry records M023 implemented and closed; `tests/tooling/test_postgres_test_gating.py` and `.github/workflows/ci.yml` register the new test; the evidence directories `artifacts/qualification/public-production-m020/` and `artifacts/qualification/public-production-m009/` hold the sanitized final rerun reports and indexes; `tests/tooling/test_closure_record_citations.py` registers this record.
- Operator guidance: shared coordination still serializes on its hot keys, and the M009 evidence records the measured degradation and binding limits; any runtime, pool, transport, or coordination-throughput change needs a separate accepted decision and evidence plan.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | The final corrected binary still shows measured PostgreSQL degradation at higher concurrency in the M009 matrix. Raw load-cell facts include PostgreSQL single-instance 1,024-client finite `200:564, 500:460` and paced `200:574, 500:450` with 5,002 ms maximum pool waits; PostgreSQL multi-instance cells include paced 64-client per-node `200:120, 503:8` and fleet `200:114, 503:14`, finite 256 fleet `200:476, 500:10, 503:26`, and 1,024-client cells from `200:345` to `200:958` of 2,048 with 500/503/transport failures and aggregate pool waits of 25,363,067–39,965,475 ms. | Coordination saturation still bounds throughput and reliability at higher concurrency; the measured matrix is not a zero-error serving envelope or capacity guarantee. | Operators must size deployments from the measured load-cell facts in the M009 evidence index and closure; any runtime, pool, transport, or coordination-throughput improvement requires a separate accepted ADR and evidence-backed plan, and no capacity claim may exceed the measured evidence. |
| low | The concurrent regression and requalification evidence were exercised on one local PostgreSQL 17.12 test run and one representative Linux host with PostgreSQL 16.16; other PostgreSQL versions, TLS modes, multi-host network latency, and hardware are not directly exercised. | A different backend version, TLS deployment, or network topology could expose different behavior. | Keep the PostgreSQL gating/CI invocation and concurrency regression active; treat any new version or topology failure as a new corrective finding with its own evidence. |
| low | The representative reports were generated from the uncommitted working-tree binary `5ca697214a45d005d0d08c905f1a5cabfb8bb3a043042adcc7fd21e033f7b35e` at baseline `d61f67ae`, with `working_tree_dirty: true`. | Reproduction requires the recorded binary and fixture hashes and the baseline tree rather than a commit hash of this change set. | Use the recorded hashes and evidence index to reproduce; regenerate from a committed baseline if a later release qualification requires commit-pinned artifacts. |

No critical or high finding is open. The medium finding is a measured binding-limit finding recorded for operator sizing, not an unresolved correctness defect, and no corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M023 is implemented and closed, resolving the shared-coordination snapshot-before-lock defect exposed by the first M009 matrix while preserving serializable isolation, lease/fencing semantics, and fail-closed behavior. The corrected binary was requalified through the M020 paced-stream reproduction and the full 51-cell M009 matrix; M009 is closed separately with its measured degradation and binding limits recorded honestly. Historical closure records and accepted ADRs are unchanged, and no runtime, transport, configuration, schema, or financial change is authorized.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/023-postgresql-shared-coordination-lock-ordering-and-concurrency-corrective.md` is registered with status `implemented`.
- `plans/subsystems/public-production-roadmap.md` adds the M023 body, dependency/status/risk/completion updates, and the M023 closed status row with this record linked.
- `plans/registry.md` updates the Public production active row, adds the M023 implemented row, updates the M009 unblock audit and closure records, and links this closure record.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
