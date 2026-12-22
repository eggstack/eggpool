# Public Production Milestone 013 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/013-postgresql-fail-closed-and-contract-execution-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-13--postgresql-fail-closed-execution-and-persistence-contract-corrective`

Repository baseline reviewed: `6c6913b8` (branch `feat-auto-20261217-281a7a49`), schema head v88; this milestone claims no migration and no schema change.

Implementation commits or pull requests:

- Working-tree change set against `6c6913b8` — M013 implementation and this closure record land together in one corrective commit; no separate implementation commit precedes this record.

## 1. Executive finding

Milestone 013 is closed. The PostgreSQL adapter now owns one fail-closed URL/TLS validation interface that refuses TCP `sslmode=disable`, default, and `prefer` modes and permits `sslmode=disable` only on a Unix-socket host, with secret-free errors. Every server entry point migrates before coordination state, leases, background tasks, or serving; `run_with_digest` migrates before its own listener bind and the caller-owned variants drop their supplied listener unused on failure. PostgreSQL-gated tests no longer return success when `EGGPOOL_TEST_POSTGRES_URL` is absent: default runs mark them ignored, selected `--ignored` runs fail explicitly without the URL, and CI selects each target with exact helper filters. The operation catalog is now consumed by the production checked-transaction path, which refuses absent, mismatched, or unsupported locking declarations before commit and has PostgreSQL witnesses for each locking class. Dashboard and operator time windows read one synchronous database UTC instant through the shared helper and bind explicit half-open bounds.

No schema, migration, schema manifest version, configuration leaf, public route, request/response field, dependency, or runtime/transport ceiling changed. M015's financial semantics and M016's `check_config` call site remain their own milestones; public-production M017 remains blocked on `routing-policy-capacity` M003 closure, and public-production M009 remains blocked.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One PostgreSQL URL/TLS validation owner refuses unsafe TCP plaintext modes, accepts structurally valid TCP TLS and Unix-socket `sslmode=disable`, rejects malformed or unsupported input, and emits no URL, user, password, host, or raw environment value | `rust/src/db/postgres.rs:86`, `rust/src/db/postgres.rs:397-480`, `rust/src/db/postgres.rs:486-506` | pass | Unit tests cover TCP `disable`, default, and `prefer` refusal, TLS-required acceptance, Unix-socket `disable`, malformed input, unsupported modes, missing host, and secret-free error display. |
| `Database::open` uses the shared validation owner before TLS, pool creation, or dial, and the interface is exported for M016's later `check-config` call-site move without a second parser | `rust/src/db/postgres.rs:397-480`, `rust/src/db/postgres.rs:486-506` | pass | `pool_open_rejects_unsafe_tcp_url_before_tls_or_connect` and the subprocess helper prove refusal before a connection attempt; M013 does not edit `runtime.rs`. |
| Every server entry point validates and migrates before coordination, leases, tasks, or serving; `run_with_digest` migrates before binding and caller-owned listeners are dropped unused on failure | `rust/src/server/mod.rs:1116`, `rust/src/server/mod.rs:1142`, `rust/src/server/mod.rs:1438`, `rust/src/server/mod.rs:1518`, `rust/src/server/mod.rs:2348`, `rust/src/server/mod.rs:2400`, `rust/src/server/mod.rs:2471` | pass | Fresh-database, version-ahead, bind-failure, and all-entry-path tests prove migration precedes effects and no partial serving occurs. |
| PostgreSQL tests have explicit ignored or required-run semantics; a selected `--ignored` run without the URL fails naming `EGGPOOL_TEST_POSTGRES_URL`; CI uses exact `--ignored` helper filters | `.github/workflows/ci.yml:94-103`, `rust/tests/postgres_migrations.rs:246`, `rust/tests/postgres_migrations.rs:291`, `tests/tooling/test_postgres_test_gating.py:16` | pass | The missing-URL probe exited 101 with the required variable named; the default suite reports the PostgreSQL tests as ignored, not silently successful. |
| The operation catalog is the single locking/concurrency declaration; checked production transactions consume its spec, refuse absent or mismatched declarations before running the closure, and PostgreSQL witnesses cover every locking class | `rust/src/db/operation_catalog.rs:69`, `rust/src/db/operation_catalog.rs:239`, `rust/src/db/connection.rs:1499`, `rust/src/db/connection.rs:3565`, `rust/src/db/connection.rs:3635`, `rust/src/db/connection.rs:3742-3919`, `rust/src/db/connection.rs:5299`, `rust/src/db/connection.rs:5328` | pass | Checked commands validate execution traces against explicit row-lock, unique-constraint, version-equality, optimistic-CAS, or serializable classes; unknown named operations and mismatched specs roll back before execution. |
| One synchronous database-clock UTC helper is shared by dashboard and operator windows; each logical query reads one instant and binds explicit half-open bounds | `rust/src/db/contract/clock.rs:11`, `rust/src/db/domains/dashboard.rs:71`, `rust/src/db/domains/dashboard.rs:1206`, `rust/src/db/domains/dashboard.rs:1231`, `rust/src/db/domains/operator.rs:775`, `rust/src/db/domains/operator.rs:887`, `tests/tooling/test_database_utc_clock.py:1` | pass | The helper owns `SELECT unixepoch('now')` on the active backend; period-bound tests cover supported spans and half-open edges, and no direct `datetime('now')` remains in the affected queries. |
| PostgreSQL concurrency witnesses synchronize on observable row locks, unique constraints, barriers, or bounded timeouts; no fixed sleep or yield-count loop establishes a result | `rust/tests/postgres_concurrency.rs:198`, `rust/tests/postgres_concurrency.rs:216`, `rust/tests/postgres_concurrency.rs:252`, `rust/tests/postgres_concurrency.rs:662`, `rust/tests/postgres_concurrency.rs:994` | pass | Selected PostgreSQL 17.12 runs passed 11 tests with 1 helper filtered; the checked-locking and expired-budget-hold witnesses use fixture synchronization. |
| Focused, default/no-default strict Clippy, isolated serial workspace, selected PostgreSQL, tooling, release-document, and whitespace gates pass | Section 4 below; `tests/tooling/test_postgres_test_gating.py:16`, `tests/tooling/test_database_utc_clock.py:1` | pass | Full default suite: 2,202 passed, 0 failed, 49 ignored across 137 binaries; selected PostgreSQL runs passed with actual counts recorded below. |
| No schema, migration, checksum, schema manifest, public route, request/response field, stored vocabulary, dependency, or historical closure changes | Section 4 diff scope; `plans/closure/public-production/012-status.md:1` | pass | Schema head stays v88; no migration file or checksum entry changed; M015 owns the paired v89 migration. |

## 3. Production implementation evidence

- `rust/src/db/postgres.rs` now exports one URL/TLS validation interface used by `Database::open` and the pool-open path; errors are typed and secret-free. The validation rules distinguish TCP hosts (TLS required, plaintext fallback refused) from Unix-socket hosts (where `sslmode=disable` remains valid).
- `rust/src/server/mod.rs` shares one startup preparation order across `run_with_digest`, `serve_listener`, and `serve_listener_with_inference`; database validation and migrations complete before coordination, leases, background tasks, or serving. Injection tests prove version-ahead, migration failure, and bind failure refuse before persisted or served effects.
- `rust/src/db/operation_catalog.rs`, `rust/src/db/connection.rs`, and `rust/src/db/sql.rs` couple declared operation specs to production checked transactions. The trace check refuses missing, unknown, or unsatisfied locking classes before commit; named reads use a consistent snapshot and reject writes.
- `rust/src/db/contract/clock.rs` defines the single synchronous `database_utc_now` helper. `rust/src/db/domains/dashboard.rs` and `rust/src/db/domains/operator.rs` use it to bind explicit half-open bounds instead of recomputing `datetime('now')` inside a result.
- PostgreSQL-gated tests in `rust/tests/postgres_migrations.rs`, `rust/tests/postgres_configuration.rs`, `rust/tests/schema_manifest_postgres.rs`, `rust/tests/postgres_concurrency.rs`, `rust/tests/persistence_contract.rs`, `rust/tests/multi_instance.rs`, and the coordination/task-supervisor fixtures now carry explicit `#[ignore]` annotations and required-URL helpers. `.github/workflows/ci.yml` selects them with `--ignored --test-threads=1` and exact helper skips.
- Tooling guards `tests/tooling/test_postgres_test_gating.py` and `tests/tooling/test_database_utc_clock.py` keep the ignored/required contract and the single UTC helper from drifting. Documentation in `docs/deployment.md`, `architecture/deep-dive-deployment.md`, and `architecture/deep-dive-database.md` states TCP TLS fail-closed behavior, Unix-socket exception, startup migration ordering, executable operation specs, and the shared UTC bound.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-full.XXXX)
XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Selected PostgreSQL commands used a fresh disposable local PostgreSQL 17.12 database through `EGGPOOL_TEST_POSTGRES_URL`; the URL is omitted from this record because it is environment-only:

```bash
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --ignored --test-threads=1 --skip postgres_migrations_case_worker --skip postgres_migrations_case_cleanup
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_configuration -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --ignored --test-threads=1 --skip postgres_schema_manifest_case_worker --skip postgres_schema_manifest_case_cleanup
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --ignored --test-threads=1 --skip postgres_contract_case_worker
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --lib coordination::postgres_tests::postgres_coordination_fixture_uses_a_disposable_schema -- --ignored --exact --test-threads=1 --skip postgres_coordination_child_checks
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --lib task_supervisor::postgres_maintenance_tests::postgres_maintenance_fixture_uses_a_disposable_schema_and_unique_url_env -- --ignored --exact --test-threads=1 --skip postgres_maintenance_child_checks
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
```

The required missing-URL probe was:

```bash
env -u EGGPOOL_TEST_POSTGRES_URL -u EGGPOOL_TEST_POSTGRES_URL_MAIN cargo test --manifest-path rust/Cargo.toml --test postgres_migrations postgres_empty_to_head_migrates_once_then_noops -- --ignored --exact --test-threads=1
```

### Results

- Formatting, strict Clippy in both profiles, and the no-default check and Clippy: exit 0.
- Isolated serial workspace suite: 137 test binaries; 2,202 passed, 0 failed, 49 ignored. The ignored set is 45 PostgreSQL-URL-gated tests, one subprocess-only URL-policy helper, one schema-manifest asset regeneration helper, one manual dashboard qualification test, and one Ollama live-embedding test.
- Focused default runs: `db::postgres::tests::` 10 passed and 1 ignored; `operation_contract_tests` 7 passed; `server::tests::` 11 passed; `persistence_contract` 11 passed and 2 ignored; `multi_instance` selected ignored run 14 passed and 0 failed in 57.39 s against disposable local PostgreSQL 17.12.
- Selected PostgreSQL runs: `postgres_migrations` 7 passed and 3 filtered; `postgres_configuration` 3 passed; `schema_manifest_postgres` 2 passed and 2 filtered; `postgres_concurrency` 11 passed and 1 filtered; `persistence_contract` 1 passed and 12 filtered; coordination fixture 1 passed and 700 filtered; task-supervisor maintenance fixture 1 passed and 700 filtered.
- Missing-URL probe: exit 101; 0 passed, 1 failed, 9 filtered; the failure named `EGGPOOL_TEST_POSTGRES_URL must be set and non-empty; EGGPOOL_TEST_POSTGRES_URL is required for this PostgreSQL test` at `rust/tests/postgres_migrations.rs:246:13`. No test returned success without the URL.
- Tooling and docs: `ruff format --check` reported 125 files already formatted; `ruff check` passed; `pyright scripts/` reported 0 errors; `validate_release_docs.py` passed over 7 documents; the full tooling suite passed 638 tests with 1 skipped; the closure-citation guard covers this record after the planning update; `git diff --check` exited 0.
- Environment scope: PostgreSQL evidence is from the selected disposable local runs only; no hosted-CI or representative-Linux hardware result is claimed.

## 5. Invariant review

- PostgreSQL URLs remain environment-only. Validation errors name only the configuration key or environment-variable name, never the URL, user, password, host, or raw environment value. A TCP host cannot use `sslmode=disable` or silently fall back to plaintext; a Unix-socket host may use it. The existing Rustls provider and WebPKI roots remain.
- Every server entry path validates and migrates before coordination, leases, background tasks, or serving. `run_with_digest` binds only after migration; caller-owned listener variants drop their listener unused on failure. No SQLite fallback appears.
- PostgreSQL tests have explicit ignored or required-run semantics. A selected run without the URL fails with the required variable named. Subprocess-only helpers remain parent-owned and filtered from CI selections; no test is suppressed to improve a count.
- The operation catalog is the single locking/concurrency declaration. A production checked command either satisfies its declared locking class or is refused before commit; no second locking vocabulary or backend-unenforced lock claim was added. No transaction or row lock is held across provider, stream, or file I/O.
- Single mode and SQLite keep one connection, one serialized gate, one worker, and WAL/NORMAL behavior. No SQL transpiler is introduced. The shared UTC helper computes one database instant per query result; a node-local clock never substitutes, and M015's financial settlement and hold-expiry semantics were not changed here.
- No schema, migration, checksum, manifest version, configuration leaf, public route, response field, dependency, or runtime/transport ceiling changed. No historical closure record was rewritten; strict Clippy remains `-D warnings` and Rust tests run serially.

## 6. Failure and recovery review

- Validation failure refuses startup before a pool, dial, migration, lease, or listener effect. Error paths are secret-free and behave identically across restart.
- Migration failure, checksum drift, or version-ahead refusal stops every entry point before coordination, background tasks, or serving. The listener-owning entry point refuses before bind; caller-owned listeners are dropped unused. Restart retries the same fail-closed order and never serves a partially migrated schema.
- A selected PostgreSQL test without the URL fails; the default suite reports it ignored. Subprocess workers are not selected standalone.
- A checked transaction with a missing, read-incompatible, or locking-incompatible spec rolls back before commit. Cancellation keeps the existing PostgreSQL rollback ownership; no transaction or row lock spans I/O. PostgreSQL concurrency witnesses synchronize on observable row/constraint/barrier state with bounded timeouts, never fixed sleeps.
- A failed database-clock read aborts the query or transaction; there is no node-clock fallback. One explicit bound prevents a result from including a row from one clock value and excluding a row from another.
- No runtime task, lease, or coordination state was added beyond the existing startup and transaction paths.

## 7. Migration and compatibility review

This milestone claims no schema change, migration, checksum, schema manifest version, configuration leaf, public route, request/response field, or stored-vocabulary change. Schema head remains v88. The PostgreSQL URL remains under `[database].url_env`; only its validation becomes fail-closed for TCP plaintext modes. A Unix-socket `sslmode=disable` deployment remains valid, and existing TLS/WebPKI ownership is unchanged.

Existing SQLite and PostgreSQL query results and period semantics are preserved; affected dashboard/operator windows now bind one database UTC instant instead of recomputing it. Existing manual ignored tests keep their manual reasons. CI command changes add `--ignored` selections and exact helper filters without changing test semantics. The default suite's ignored count becomes truthful and is separately recorded by M016. Hosted-CI execution is not claimed from the local evidence.

## 8. Security review

- No URL, user, password, host address, credential, or raw environment value appears in validation errors, logs, diagnostics, or `check-config`-facing output. The shared validation owner exposes only a typed, secret-free error.
- TCP PostgreSQL connections cannot disable TLS or fall back to plaintext. Only a Unix-socket host may use `sslmode=disable`; existing Rustls and WebPKI roots remain the certificate source.
- No new authentication path, public route, privilege, stored secret, or configuration leaf was added. The operation catalog metadata and failure messages are secret-free and do not change authorization or billing privilege boundaries.
- PostgreSQL tests use disposable local databases and synthetic fixtures; no secret, URL, prompt, raw body, or provider content enters a plan, log, closure record, or diagnostic. The missing-URL failure names only the required environment-variable name.
- The shared UTC helper prevents a query from straddling two database-clock readings without broadening data access or exposing time-source details to callers.

## 9. Documentation and operations

- `docs/deployment.md` states the TCP PostgreSQL TLS requirement, the refused plaintext fallback, the Unix-socket `sslmode=disable` exception, and migration-before-coordination startup ordering.
- `architecture/deep-dive-deployment.md` records the shared startup ordering and fail-closed database prerequisite on every entry path.
- `architecture/deep-dive-database.md` records the consumed `OperationSpec` locking metadata and the shared synchronous UTC bound; M016 separately corrects the broader production `sql::Connection` versus typed-contract description and preserves these facts.
- `plans/subsystems/public-production-roadmap.md` and `plans/registry.md` mark M013 implemented and closed through this record. `.github/workflows/ci.yml` carries the explicit `--ignored` PostgreSQL selections and exact helper filters, and the tooling guards keep test gating and UTC ownership from drifting.
- Operators run selected PostgreSQL evidence with a disposable database and `EGGPOOL_TEST_POSTGRES_URL`; a missing URL is a hard failure, not a skip. Hosted-CI and representative-hardware evidence remain separately scoped.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The hosted GitHub Actions workflow was not executed in this local session; PostgreSQL evidence comes from disposable local PostgreSQL 17.12 runs. | A hosted-runner-specific failure in the selected helper filters or workflow wiring would not be observed by the local runs. | Run the workflow on a hosted PostgreSQL runner when available; the local selected runs and tooling guard remain the evidence for this closure. |

No critical, high, or medium finding is open. The missing-URL probe is a passing negative check, not an unresolved defect.

## 11. Roadmap disposition

Milestone closed. The one PostgreSQL URL/TLS validation owner and the one synchronous database UTC helper are available to their later consumers. Public-production M015 and M016 may proceed with their own financial and documentation scope; public-production M009 remains blocked on representative Linux hardware and PostgreSQL service evidence, and public-production M017 remains blocked on `routing-policy-capacity` M003 closure.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/implementation/public-production/013-postgresql-fail-closed-and-contract-execution-corrective.md` status `ready` → `implemented`.
- `plans/subsystems/public-production-roadmap.md` section 12 row `public-production M013` status `closed` with this record linked.
- `plans/registry.md` Public production active row, dependency-ready row, and recently-closed table record M013 implemented and closed through `plans/closure/public-production/013-status.md`.
- `tests/tooling/test_closure_record_citations.py` includes this record so the shape, citation, vocabulary, unresolved-finding, and open-corrective-plan checks cover it.
