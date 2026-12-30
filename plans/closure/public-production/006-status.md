# Public Production Milestone 6 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-6--postgresql-backend-for-single-node-public-deployments`

Repository baseline reviewed: `6f0b158c` (implementation head `b6b3fbda`), schema head v87.

Implementation commits or pull requests:

- `729ec2a5` — start public-production M006: plan, registry, and roadmap active.
- `b6b3fbda` — implement the PostgreSQL adapter and pool, backend-neutral SQL facade, generated schema baseline and live parity, migration/checksum authority, configuration and reload rows, SQLite-only isolation, dual-backend tests and CI job, and operator documentation.

## 1. Executive finding

Milestone 006 is closed. `[database].backend = "postgres"` now selects a single-node, async PostgreSQL backend behind the shared persistence contract and one logical schema authority. SQLite remains the default: its one connection/gate/worker, WAL/NORMAL, v1-v87 migration chain, checksum inventory, backup/checkpoint/qualification behavior, local configuration, and public bytes are unchanged.

The implementation includes the bounded pure-Rust-TLS pool and typed failure boundary (`rust/src/db/postgres.rs`), the backend-neutral SQL facade (`rust/src/db/sql.rs`), cancellation-safe lease and transaction ownership (`rust/src/db/connection.rs`), the generated `087` PostgreSQL baseline and checksums from the v87 manifest (`rust/assets/db/postgres/`, `scripts/generate_postgres_schema.py`), live parity and drift validation (`rust/src/db/schema_manifest.rs`), advisory-lock serialized per-migration transactions (`rust/src/db/migrations.rs`), and converted owned domain operations under `rust/src/db/domains/`. No SQL transpiler, automatic SQL translation layer, generic SQL rewriter, or second domain implementation was added.

Configuration, reload classification, default-on `postgres` feature parity, no-default typed refusal, SQLite-only maintenance refusal, and secret-free diagnostics are covered by focused tests. No multi-instance coordination, cluster mode, task leadership, runtime or transport ceiling, public route or output, or settlement contract changed. The dual-backend and PostgreSQL-targeted checks ran locally against PostgreSQL 17 over a Unix socket. The hosted CI job is authored and passes workflow hygiene; no hosted CI run occurred in this session and none is claimed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `[database].backend = "postgres"` runs a single-node public instance through the shared persistence contract, while SQLite remains the default and local behavior is unchanged | `rust/src/db/postgres.rs`, `rust/src/db/sql.rs`, `rust/src/db/connection.rs`, `rust/src/config.rs`, `rust/tests/postgres_configuration.rs`, `rust/tests/postgres_migrations.rs`, full default and no-default suites | pass | The adapter selects PostgreSQL only through the explicit leaf; the default `DatabaseBackend::Sqlite` path and its SQLite gate/worker remain unchanged. |
| A generated PostgreSQL `087` baseline and checksum ledger come from the single v87 schema authority, with live parity, deliberate drift failure, and shared trigger coverage | `rust/assets/db/postgres/087_postgres_baseline.sql`, `rust/assets/db/postgres/checksums.json`, `rust/assets/db/schema_manifest.json`, `rust/src/db/schema_manifest.rs`, `scripts/generate_postgres_schema.py`, `rust/tests/schema_manifest_postgres.rs`, `rust/tests/schema_manifest.rs`, `tests/tooling/test_postgres_schema_generation.py` | pass | The generated baseline contains 83 `CREATE TABLE` statements plus compatibility functions, triggers, and seed rows; SQLite migrations v1-v87 and the schema head remain v87. |
| PostgreSQL migrations take an advisory lock, validate immutable checksums, serialize ledger work, refuse a newer schema, and roll back cancelled or failed work | `rust/src/db/migrations.rs`, `rust/tests/postgres_migrations.rs` | pass | All six focused migration tests pass; the lock always unlocks, checksums are validated before and after lock acquisition, and each pending migration runs in a guarded transaction. |
| All owned domains use the backend-neutral persistence contract without a SQL transpiler, automatic translation, or duplicated domain rules | `rust/src/db/domains/*.rs`, `rust/src/db/sql.rs`, `rust/src/db/hot_statements.rs`, `tests/tooling/test_persistence_boundary.py`, full suites | pass | Dialect behavior stays adapter-owned; placeholder and scalar/namespace adaptation is narrow; the hot-statement census keeps its bounded capacity and strips adapter `FOR UPDATE`. |
| Concurrent PostgreSQL sessions preserve budget, admission, ledger, credit, plan-period, settlement, reservation, generated-id, and cancellation invariants | `rust/tests/postgres_concurrency.rs` | pass | 9 passed and 1 ignored; independent connections cover budget hold/release, admission split, ledger postings, credit replay conflict, plan-period uniqueness, settlement/finalization, reservation-state guards, generated ids, and transaction cancellation without fixed sleeps. |
| Configuration, reload policy, compiled-feature boundary, environment-only credentials, secret redaction, and SQLite-only maintenance refusal fail closed | `rust/src/config.rs`, `rust/src/config_reload_policy.rs`, `rust/src/runtime.rs`, `rust/src/operations/backup.rs`, `rust/src/task_supervisor.rs`, `rust/tests/postgres_configuration.rs`, `rust/tests/persistence_contract.rs` | pass | `url_env` names an environment variable only; missing, empty, or URL-like names and pool bounds outside 1..=64 are refused; no-default builds reject PostgreSQL configuration with a typed error; SQLite-only commands refuse without creating a local SQLite file. |
| SQLite remains the local default and its checkpoint/backup/restore/qualification behavior stays as shipped | `rust/src/db/connection.rs`, `rust/src/db/migrations.rs`, `rust/src/operations/backup.rs`, `rust/tests/persistence_contract.rs`, full default and no-default suites | pass | Existing SQLite tests and migration inventory remain unchanged; SQLite-only maintenance is an explicit capability, and PostgreSQL does not schedule it. |
| No multi-instance coordination, cluster mode, shared limiters, task leadership, runtime/transport ceiling, public route/output, or settlement contract change is introduced | `rust/src/db/postgres.rs`, `rust/src/config.rs`, `rust/src/operations/backup.rs`, `rust/src/task_supervisor.rs`, full suites, documentation diff | pass | The backend is single-node only; multi-instance public serving remains public-production M007 and public-scale qualification remains public-production M009. |
| Operator documentation describes PostgreSQL configuration, TLS/least privilege, pool sizing, migrations, backup/PITR responsibility, and the SQLite-only boundary | `docs/configuration.md`, `docs/deployment.md`, `docs/backup-restore.md`, `rust/config.example.toml`, `rust/config.sbc.example.toml`, `architecture/deep-dive-database.md`, `AGENTS.md` | pass | `uv run python scripts/validate_release_docs.py` validates all 7 release docs; no real database URL is committed. |
| A dual-backend CI job is authored with a PostgreSQL 17 service, serial focused targets, workflow hygiene, and no secret in the repository | `.github/workflows/ci.yml`, `scripts/validate_workflow_hygiene.py` | pass | The job uses the service `postgres:17` and job environment `EGGPOOL_TEST_POSTGRES_URL`; workflow hygiene passes all 7 workflows. |
| Full default and no-default build, lint, serial test, dependency-policy, release-build, tooling, documentation, and workflow checks pass locally | Commands and results in section 4 | pass | Local macOS arm64 verification used a local PostgreSQL 17 Unix socket; no-hosted-CI result is claimed. |
| The hosted CI dual-backend job has an observed successful run | `.github/workflows/ci.yml` | not run | No hosted CI run occurred in this session; section 10 carries the low finding and the required follow-up. |

## 3. Production implementation evidence

- `rust/Cargo.toml` and `rust/Cargo.lock`: default features are `["ssh", "postgres"]`; `tokio-postgres = "=0.7.19"` and `tokio-postgres-rustls = "=0.14.0"` with `ring` and `webpki-roots` provide the PostgreSQL driver and pure-Rust TLS, without OpenSSL. The optional `postgres` feature carries the compiled capability and is default-on.
- `rust/src/db/postgres.rs`: `PostgresPool`, `PostgresLease`, bounded pool permits (configuration range 1..=64, default 8), idle clients, a 5-second acquisition timeout, pure-Rust TLS, fail-closed `open` reading the environment variable named by `url_env`, redacted typed errors, `discard()`, and lease return on drop.
- `rust/src/db/sql.rs`: backend-neutral `Connection`, `Statement`, `Row`, `Params`, and `Error` facade with SQLite and PostgreSQL arms. Adaptation is limited to `?N` to `$N` placeholders and scalar/namespace differences; no general SQL rewriting or translation engine exists.
- `rust/src/db/connection.rs`: PostgreSQL blocking work owns a `PostgresLease` moved into `spawn_blocking`; a cancellation guard triggers rollback instead of COMMIT; commit and rollback mark finished before awaiting; drop rollback waits on the gate and discards the lease if cleanup fails; one-shot and transaction calls are serialized.
- `rust/src/db/migrations.rs`: PostgreSQL migrations validate embedded checksums before taking an advisory lock, re-read the ledger after locking, check cancellation between migrations, run each pending migration in a guarded transaction, roll back cancelled or failed in-flight work, and discard the lease when rollback or unlock fails. A database schema newer than the binary refuses to serve.
- `rust/assets/db/schema_manifest.json`, `rust/assets/db/postgres/087_postgres_baseline.sql`, and `rust/assets/db/postgres/checksums.json`: one logical schema authority remains at head v87; the PostgreSQL baseline and checksum ledger are generated by `scripts/generate_postgres_schema.py --write` and embedded by `rust/build.rs`. The baseline has 83 `CREATE TABLE` statements, compatibility functions, triggers, and seed rows; the baseline checksum is recorded in `checksums.json`. The SQLite v1-v87 migration files and checksums remain immutable.
- `rust/src/db/schema_manifest.rs`: live PostgreSQL validation against raw introspection, parity normalization for quoted identifiers, foreign-key actions, index direction, precedence-aware CHECK expressions, the `_migrations` digest, seed rows, and the shared PostgreSQL trigger equivalents; deliberate drift or manifest mutation fails closed.
- `rust/src/db/domains/*.rs`: every owned domain operation uses the neutral facade (`sql_call`, `sql_transaction`, `sql_with_named_transaction`, `sql_call_with_read_kind`), with dialect-specific locking, upsert, boolean, lower-case, double-precision, truncating-average, integer-time, compatibility sequence, portable time-format, and UTC window behavior kept in adapter-owned operations. `rust/src/db/hot_statements.rs` keeps the 64-entry hot-statement census and normalizes adapter `FOR UPDATE`.
- `rust/src/config.rs`, `rust/src/config_reload_policy.rs`, `rust/src/runtime.rs`: `DatabaseBackend` defaults to SQLite; `backend`, `url_env`, and bounded `pool_max_connections` are validated and restart-required; a PostgreSQL configuration without the compiled feature or with a missing, empty, or URL-like `url_env` fails with a typed, secret-free error. Under PostgreSQL, existing SQLite leaves are inert and a bounded startup/check-config notice names them as ignored.
- `rust/src/operations/backup.rs`, `rust/src/runtime.rs`, `rust/src/task_supervisor.rs`: PostgreSQL refuses SQLite-owned checkpoint, backup, restore, vacuum, qualification, backup-cron, and gated maintenance with typed errors or disables the corresponding task; no local SQLite file is created and no SQLite maintenance behavior is silently no-op'd.
- Tests and CI: `rust/tests/postgres_concurrency.rs`, `rust/tests/postgres_migrations.rs`, `rust/tests/postgres_configuration.rs`, `rust/tests/schema_manifest_postgres.rs`, and the extended `rust/tests/persistence_contract.rs`; `tests/tooling/test_postgres_schema_generation.py` and `tests/tooling/test_persistence_boundary.py`; `.github/workflows/ci.yml` adds the PostgreSQL 17 service job with serial execution of `persistence_contract`, `postgres_migrations`, `postgres_configuration`, `schema_manifest_postgres`, and `postgres_concurrency`.
- Documentation: `architecture/deep-dive-database.md` describes the two-backend contract, PostgreSQL adapter/pool/TLS, generated baseline and parity, migration lock/checksum, dialect/trigger behavior, and SQLite boundary; `AGENTS.md` records the feature and paired-migration conventions; `docs/configuration.md`, `docs/deployment.md`, `docs/backup-restore.md`, `rust/config.example.toml`, and `rust/config.sbc.example.toml` carry the operator surface.

No multi-instance capability, shared coordination lease, task election, new public or admin route, runtime flavor, transport ceiling, payment instrument, or settlement-contract change landed. The single SQLite connection/gate/worker, WAL/NORMAL, current-thread runtime, streaming bridge, and prepared-statement boundary remain intact.

## 4. Verification executed

### Commands run

Run from the repository root. The local PostgreSQL 17 URL was supplied through `EGGPOOL_TEST_POSTGRES_URL` and is represented by a disposable-URL placeholder here; no real URL or password was committed.

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
EGGPOOL_TEST_POSTGRES_URL='<local-disposable-postgres-url>' cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL='<local-disposable-postgres-url>' cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL='<local-disposable-postgres-url>' cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL='<local-disposable-postgres-url>' cargo test --manifest-path rust/Cargo.toml --test postgres_configuration -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL='<local-disposable-postgres-url>' cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL='<local-disposable-postgres-url>' cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run pytest tests/tooling/ -q --tb=short --maxfail=5
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_workflow_hygiene.py
git diff --check
~~~

### Results

- Formatting, strict default Clippy, no-default check, and no-default strict Clippy: pass, all exit 0.
- Full serial Rust workspace suite against local PostgreSQL 17: pass, 134 test binaries with 2,159 passed, 0 failed, 5 ignored.
- Focused PostgreSQL targets: `postgres_concurrency` 9 passed, 1 ignored, 0 failed; `postgres_migrations` 6 passed; `postgres_configuration` 2 passed; `schema_manifest_postgres` 2 passed; `persistence_contract` 12 passed, 1 ignored.
- Full no-default serial Rust suite: pass, 2,128 passed, 0 failed, 3 ignored. An earlier invocation hit a 600-second command limit before completion with no reported failures; the complete rerun exited 0.
- `cargo deny check`: pass for advisories, bans, licenses, and sources; only existing duplicate and yanked warnings remain.
- Locked release build: pass, finished in 1m49s.
- Tooling suite: 605 passed, 1 skipped. Ruff format and Ruff check pass; Pyright reports 0 errors, 0 warnings, and 0 informations; `validate_release_docs.py` passes for 7 release docs; workflow hygiene passes all 7 workflows; `git diff --check` is clean.
- Environment: local macOS arm64 host with PostgreSQL 17 over a Unix socket. Hosted CI execution: not run.

## 5. Invariant review

- **SQLite remains the default and is unchanged.** `DatabaseBackend::Sqlite` is the default; the one connection/gate/worker, WAL/NORMAL, v1-v87 migrations, checksums, backup/checkpoint/qualification behavior, and existing local tests remain untouched. The full default and no-default suites pass.
- **A configured PostgreSQL backend never falls back to SQLite or creates a local file.** `PostgresPool::open` fails closed with a typed error on unavailable or invalid configuration; the runtime refuses PostgreSQL without the compiled feature; SQLite-only commands return a typed refusal instead of writing a local file.
- **Credentials come only from the environment variable named by `url_env`.** The configuration model stores a variable name, not a value; validation rejects missing, empty, or URL-like names without echoing them; driver errors are redacted; logs, API errors, diagnostics, and configuration output do not carry the URL or password.
- **One persistence contract and one schema authority remain in force.** Owned domains use typed operations under `rust/src/db/domains/`; dialect differences stay adapter-owned; `rust/assets/db/schema_manifest.json` is the single logical authority at v87; there is no duplicated repository logic and no automatic SQL translation.
- **Schema parity and immutable checksums are mandatory.** The generated baseline and checksum ledger match the manifest, live PostgreSQL parity validates tables, constraints, indexes, triggers, seed rows, and ledger state, and deliberate mutation or drift fails validation.
- **No connection or transaction crosses provider I/O, response streaming, or HTML rendering.** Pool leases are bounded and returned on every success, error, and cancellation path; the cancellation guard triggers rollback instead of COMMIT; commit and rollback mark completion before awaiting; the streaming lifecycle tests and `transaction_cancellation` case pass.
- **No multi-instance coordination, cluster mode, shared rate limiter, task leader election, or new public or admin route is introduced.** The backend is single-node; multi-instance serving remains public-production M007 and public-scale qualification remains public-production M009.
- **No payment, instrument, or settlement contract change is introduced.** Existing settlement and financial ownership remains; PostgreSQL concurrent tests prove the existing financial rules across independent sessions.

## 6. Failure and recovery review

- **Unavailable or misconfigured PostgreSQL:** startup and operations fail closed with a typed, secret-free error; no SQLite fallback or local state is served; the configuration tests cover missing, empty, URL-like `url_env`, invalid pool bounds, and feature-absent refusal.
- **Pool exhaustion:** the bounded permit pool and 5-second acquisition timeout return a classified busy/unavailable error instead of waiting forever; cancellation returns any acquired permit and lease safely.
- **Deadlock or serialization failure:** adapter handling stays within the operation contract; non-idempotent financial commands are not blindly retried, and any fresh retry re-checks state inside its own transaction.
- **Migration contention, checksum mismatch, or schema-ahead:** the advisory lock serializes migrators; checksum validation occurs before locking and the ledger is re-read after locking; a failed migration rolls back its transaction; a newer database schema refuses to serve; the concurrent-migrator case and version-ahead tests pass.
- **Cancellation:** blocking PostgreSQL work owns the lease inside `spawn_blocking`; dropping a future triggers rollback instead of COMMIT; commit and rollback mark finished before awaiting so `Drop` cannot issue a competing rollback; cleanup failure discards the lease. The transaction-cancellation test passes under a bounded timeout.
- **Restart:** committed PostgreSQL state persists; in-flight streams fail with client disconnect; reservations, finalization, and reconciliation remain owned by existing idempotent paths; no SQLite checkpoint or backup task runs under PostgreSQL.
- **Duplicate delivery and contention:** row locks, conditional updates, and unique constraints protect budget hold/release, admission split, ledger posting, credit replay, plan-period uniqueness, settlement/finalization, reservation state, and generated ids; the concurrent-session suite exercises these against independent connections without fixed sleeps.
- **Malformed or unauthorized input:** configuration validation refuses invalid backend combinations without echoing secrets; unknown fields stay rejected; PostgreSQL cannot be selected without the feature; SQLite-only maintenance refuses instead of writing a local database.

## 7. Migration and compatibility review

- SQLite remains the default and its schema chain v1-v87, checksums, data files, backup/restore commands, and local behavior are unchanged. The logical schema head remains v87.
- The new PostgreSQL baseline `087` is generated from the same schema manifest and checksum ledger; a new empty PostgreSQL database applies it under the advisory lock and validates checksums and the head before serving. Future shared schema changes must update the manifest and ship paired SQLite and PostgreSQL migrations; old migrations remain immutable.
- Automatic SQLite data import/export, dual write, and cross-backend data copying are not introduced. Switching an existing deployment between SQLite and PostgreSQL requires a separately planned migration or export/import tool.
- PostgreSQL backup, PITR, replication, and high-availability responsibility is operator-owned and documented; SQLite backup/restore and checkpoint behavior remains local to the SQLite backend. SQLite-only maintenance commands and tasks refuse under PostgreSQL.
- Configuration defaults remain SQLite; `backend`, `url_env`, and `pool_max_connections` are restart-required; SQLite leaves are accepted as inert under PostgreSQL with a bounded, secret-free notice. A build without the `postgres` feature refuses PostgreSQL configuration instead of silently using SQLite.
- No public protocol, route, response, status mapping, or settlement contract changed. PostgreSQL failures map to existing storage-failure behavior; no new public status code, header, or body was added.
- Rollback is bounded by immutable checksum authority and schema-version checks: an older binary refuses a newer PostgreSQL schema rather than guessing; failed or cancelled migrations roll back their own transaction; no automatic schema downgrade or SQLite fallback exists.

## 8. Security review

- No new public or admin route, permission, or authentication path was added; the existing operator-public, member, and console access boundaries remain unchanged. SQLite-only maintenance remains behind an explicit capability.
- Database credentials are supplied only through the environment variable named by `url_env`; the configuration model, examples, logs, diagnostics, and error surfaces carry no URL or password. `check-config` names the environment variable, not its value.
- SQL parameters stay bound through the neutral facade; connection strings and SQL parameters containing secrets are not logged, returned in API errors, or embedded in diagnostics. Driver errors are redacted to classified typed errors.
- TLS is pure Rust through `tokio-postgres-rustls`, `ring`, and `webpki-roots`; no OpenSSL dependency or native TLS fallback was added. The operator documentation states TLS and least-privilege database-role requirements.
- Resource and DoS bounds are explicit: pool size is 1..=64, acquisition timeout is 5 seconds, leases are bounded and returned on error/cancellation, the migration advisory lock serializes DDL, and PostgreSQL refusal paths fail closed. No local SQLite file is created as a fallback.
- No new secret at rest, audit-manipulating path, or security-event mutation was added; existing stored-state encryption and audit ownership remain as shipped. Configuration and runtime tests assert secret-free projections and redaction.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` records the two-backend architecture: shared persistence contract, PostgreSQL adapter and pool, pure-Rust TLS, generated schema baseline, parity and drift validation, advisory-lock migrations and checksums, adapter-owned dialect behavior, and the SQLite-only capability boundary.
- `AGENTS.md` records the PostgreSQL dependency/feature and paired-migration conventions and keeps the single SQLite gate/worker invariant accurate for SQLite.
- `docs/configuration.md` documents `[database].backend`, `url_env`, and `pool_max_connections`, the SQLite defaults, restart-required reload behavior, the environment-variable-only credential rule, and the SQLite-leaf notice under PostgreSQL.
- `docs/deployment.md` documents single-node PostgreSQL configuration, TLS and least-privilege roles, pool sizing, migration behavior, PostgreSQL backup/PITR responsibility, and fail-closed startup and operation behavior.
- `docs/backup-restore.md` documents the PostgreSQL backup/PITR boundary and the typed refusal of SQLite-only backup, restore, checkpoint, vacuum, qualification, and backup-cron commands under PostgreSQL.
- `rust/config.example.toml` and `rust/config.sbc.example.toml` carry the backend, `url_env`, and pool examples without a literal credential.
- Guards and diagnostics remain aligned: `tests/tooling/test_postgres_schema_generation.py` and `tests/tooling/test_persistence_boundary.py` pass, `rust/src/runtime.rs` emits a bounded notice for ignored SQLite leaves under PostgreSQL, and the CLI returns a typed SQLite-only refusal under PostgreSQL.
- No new operator command was introduced; existing CLI and task behavior is preserved for SQLite and explicitly refused or disabled for SQLite-only maintenance under PostgreSQL.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The hosted CI dual-backend job has not executed in this session; local PostgreSQL 17 over a macOS arm64 Unix socket and local workflow-hygiene validation are the executed evidence. | No independent hosted CI result exists yet, and representative Linux hardware scale qualification remains outside this milestone. | Let the authored PostgreSQL job run on push, record its result, and keep the local disposable-URL procedure for focused runs; public-production M009 owns public-scale Linux hardware measurement. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 006 is closed and the next dependency may proceed. All exit conditions are met: `[database].backend = "postgres"` runs a single-node public instance through the shared persistence contract while SQLite remains the default and unchanged; the generated baseline and checksum ledger apply under an advisory lock with live parity and drift failure; dual-backend and concurrent-session financial tests pass; configuration, feature, secret-redaction, and SQLite-only refusal tests pass; no multi-instance, runtime/ceiling, public-output, or settlement-contract change landed; and all required local checks, tooling, documentation, and workflow-hygiene checks pass. The low hosted-CI finding does not block closure because the authored job passes local hygiene and the local PostgreSQL 17 substitute covers the dual-backend execution path; the hosted run remains required future evidence.

The hard dependency that blocked public-production M007 — public-production M006 closure — is satisfied, and ADR-0043 is accepted, so public-production M007 is promoted to ready in the same commit as this record. Public-production M009 remains blocked on public-production M007 and public-production M008 plus operational representative Linux hardware and PostgreSQL service. Public-production M010–M012 remain ready as recorded.

## 12. Registry updates

Applied in the same commit as this record: `plans/registry.md` updates the public-production subsystem summary to record M006 closed with this closure record, M007 ready, M009 blocked, and M010–M012 ready; the dependency-ready table changes the M006 row from active to implemented with this closure record and adds the M007 row as ready with the M006 closure and ADR-0043 prerequisites; the blocked-work table removes the M007 row and keeps M009; and the recently-closed table adds the M006 row with this closure record and commits `729ec2a5` and `b6b3fbda`.

`plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md` moves its status from active to implemented. The public-production M007 implementation plan moves its status from blocked to ready; public-production M006 closure and ADR-0043 acceptance are both satisfied. `plans/subsystems/public-production-roadmap.md` moves the M006 row to closed with this closure record and promotes the M007 row to ready with the M006 closure and ADR-0043 acceptance recorded.
