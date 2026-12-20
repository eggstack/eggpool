# Public Production Milestone 6 — PostgreSQL backend for single-node public deployments

Status: implemented

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-6--postgresql-backend-for-single-node-public-deployments`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariant 4 is qualified only for an explicitly configured PostgreSQL backend; invariant 14 settlement evidence remains.
- `plans/000-long-term-specification.md#5-performance-posture` — no runtime or ceiling change.
- `plans/000-long-term-specification.md#6-non-goals` — no SQL transpiler, no second domain implementation, no hosted service.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — the contract/schema rules are implemented by this milestone.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite topology unchanged.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime/ceiling change.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement boundary unchanged.

Primary class: capability

## 1. Objective

Implement the PostgreSQL backend behind the shared persistence contract and logical schema authority, exposing an explicit `[database].backend = "postgres"` configuration for a single-node public deployment. Deliver the async driver/pool adapter, generated PostgreSQL schema baseline, paired migration/checksum authority, migration advisory lock, backend-neutral error mapping, capability refusal for SQLite-only maintenance, the compiled feature/no-default refusal path, and dual-backend contract/concurrency/schema-parity tests. Preserve SQLite local behavior and do not add multi-instance serving or change runtime/transport ceilings.

## 2. Why this milestone is blocked

Hard dependencies: all three domain port milestones — `public-production` M003, `public-production` M004, and `public-production` M005 — must close, and ADR-0042 must be accepted. The backend cannot be implemented safely while any domain module still embeds SQL or calls rusqlite directly, because a second dialect would leak or duplicate semantics. Once the contract is complete, this plan is ready: manifest, contract suite, migration checksums, config/reload policy, and no-default feature pattern all exist.

## 3. Current implementation evidence

- At baseline, `rust/src/db/connection.rs` wraps one SQLite connection; `rust/Cargo.toml` has no PostgreSQL driver/pool dependency. SQLite assets live under `rust/assets/db/migrations/` with `checksums.json` embedded by `rust/build.rs`; migrations are immutable v1-v87.
- `rust/src/config.rs` already has `[database]` with SQLite leaves `path`, `busy_timeout_ms`, `wal`, `synchronous`, and `journal_size_limit`. `rust/src/db/connection.rs::DatabaseConfig` mirrors SQLite runtime settings; reload classification is restart-required for database leaves.
- `rust/src/config_reload_policy.rs` owns live-vs-restart classification; new leaves need explicit rows and schema coverage tests (the runtime lifecycle schema projection guard).
- The project already has a compiled-capability precedent: default `ssh` support is an additive feature and a build without it rejects SSH proxy configuration with a typed transport error instead of silently falling back.
- SQLite-only maintenance is embedded in the connection adapter and task supervisor: checkpoint, automatic backup/restore, SQLite qualification hooks, and backup/restore operator commands assume a local SQLite file.
- Milestones 3-5 remove raw SQL and driver types from all domain/server modules and add the logical schema manifest, backend-scope tagging, contract harness, capability interfaces, time operations, and raw-SQL guard. This milestone depends on that clean boundary.

## 4. Invariants that must not regress

- SQLite remains default, unchanged: one connection/gate/worker, WAL/NORMAL, schema v87, immutable migration chain/checksums, backup/checkpoint/qualification behavior, existing local configuration, and all existing tests.
- A configured PostgreSQL backend never falls back to SQLite, creates a local SQLite file, or serves from stale local state when PostgreSQL is unavailable; startup/operation fails closed with a typed error.
- PostgreSQL connection credentials come only from the environment variable named by `url_env`; URLs, passwords, tokens, SQL parameters containing secrets, and driver error internals never appear in logs, API errors, diagnostics, or config output. `check-config` names the env variable, not its value.
- One persistence contract and one logical schema authority remain in force: no duplicated domain repository logic and no SQL in domain modules; no automatic SQL translation.
- Schema parity and immutable checksums are mandatory; PostgreSQL migrations take an advisory lock and refuse checksum mismatch or a DB schema newer than the binary.
- No transaction/connection is held across provider upstream I/O, response streaming, or HTML rendering. Pool leases are bounded and returned on every error/cancel path.
- No multi-instance coordination, cluster mode, shared rate limiters, task leader election, or new public/admin route is added here. Runtime flavour and transport ceilings stay as shipped.
- No payment/instrument change, no settlement contract change, no secret at rest beyond existing application state.

## 5. Scope

### In scope

- Async PostgreSQL driver/pool adapter implementing the typed persistence contract and neutral error mapping, with bounded pool and connection acquisition timeout, transaction/command rollback, cancellation safety, and connection health.
- PostgreSQL DDL schema baseline generated/verified from the logical schema manifest at the frozen head (v87 unless a prior accepted migration changes the head, in which case the actual manifest head), covering tables, columns, logical types, null/empty semantics, primary/unique/check/foreign-key constraints, indexes, identity/sequence behavior, booleans, UTC/timestamp semantics, JSON-as-text, and trigger-equivalent observable effects.
- PostgreSQL migration asset set and checksum ledger, migration runner with advisory lock, applied-version/checksum validation, version-ahead refusal, and paired future-migration structure (no new shared schema change in this milestone beyond recording the baseline).
- `[database]` configuration additions: `backend` (`"sqlite"` default or `"postgres"`), `url_env` (environment variable name; required for PostgreSQL), and bounded `pool_max_connections` (finite validated range with a documented default). All are restart-required with reload-policy tests and schema coverage. Under PostgreSQL, SQLite-only leaves are accepted as inert for config compatibility and a bounded startup/check-config notice states they are ignored; they never configure PostgreSQL.
- Compiled `postgres` feature included in default builds; builds without it (including `--no-default-features`) refuse `backend = "postgres"` with a typed configuration/bootstrap error naming the unsupported capability, mirroring the SSH feature boundary.
- SQLite-only maintenance isolation: under PostgreSQL, SQLite checkpoint task is not scheduled, automatic SQLite backup refuses/disables with a clear diagnostic, and backup/restore/qualification commands return a typed "SQLite-only in this build/backend" refusal rather than no-oping or writing a local file. The operator documentation points to PostgreSQL backup/PITR.
- Dual-backend contract/concurrency tests, schema parity validator extending Milestone 2, migration tests, config/bootstrap tests, and a CI/test PostgreSQL service path.
- Single-node PostgreSQL operator documentation: config/env, TLS/least-privilege, pool sizing, migrations, backup/PITR boundary, and failure behavior.

### Explicitly out of scope

- Multi-instance serving, `[cluster]`, shared coordination leases/ports, task leadership, personal-upstream cluster refusal (`public-production` M007).
- SQLite→PostgreSQL data import/export, dual write, automatic backend migration, or replication.
- New runtime flavour, transport ceiling, or provider fan-in changes; performance envelope claim (Milestone 9).
- PostgreSQL HA/failover/backup implementation, DB encryption at rest, read replicas, row-level security, or schema changes beyond the baseline.
- Any change to public routes, response bodies, billing/payment contract, SQLite local defaults, or operator console features.
- Storing PostgreSQL URLs/passwords in config files.

## 6. Required production changes

- **Driver/TLS/pool:** add an async PostgreSQL driver and TLS stack that is pure-Rust friendly (no native OpenSSL requirement), license/advisory compatible, exact-pinned per repository policy, and verifies under `cargo deny`, locked release build, and no-default build. Select the exact crates/version during implementation and record the decision in the implementation evidence. Implement an async adapter with a bounded pool, acquisition timeout, connection setup (TLS per URL params/operator config), health check, and cancellation-safe release; no code path blocks the current-thread runtime.
- **Adapter/error contract:** implement all persistence contract operations and backend capability flags; map unique/check/foreign-key/not-found/serialization/deadlock/connection/migration errors to the neutral error taxonomy preserving existing HTTP/CLI/domain mappings. Deadlock/serialization retries, if needed, belong inside the adapter's command contract only where idempotent and bounded; never retry a non-idempotent money operation outside its transaction semantics. Log driver errors only through redacted classification.
- **Schema/migrations:** create PostgreSQL migration assets at `rust/assets/db/postgres/` (or equivalent owned directory) and a checksum ledger; generate the baseline from the logical manifest, not hand-written parallel truth. Verify every constraint/index/trigger effect via parity introspection and contract tests. Implement the PostgreSQL migrator with a session-level advisory lock, checksum validation, version tracking, one transaction per migration, fail-closed schema-newer/locked/mismatch behavior. Future shared changes use the paired migration rule from ADR-0042.
- **Concurrency semantics:** implement atomic operations using PostgreSQL row locks/conditional updates/unique constraints/serializable transactions exactly as declared by the ported operations; ensure money/budget/ledger/settlement/credit operations never rely on caller-side read-then-write. Enforce non-negative prepaid floor, no double posting/period, settlement idempotency, and reservation state guards under concurrent sessions.
- **Config/bootstrap:** add `[database].backend`, `url_env`, `pool_max_connections` with validation and restart-required reload rows; default backend SQLite and preserve all existing config behavior. Reject unknown/invalid backend, missing/empty `url_env`, unset environment variable, non-positive/out-of-range pool size, and PostgreSQL connection failure at startup with secret-free typed errors. When `backend = "postgres"`, ignore SQLite-only leaves and emit the bounded notice; never open `path`. Ensure `eggpool check-config` validates and reports the backend/env-var name without connecting with secret output or exposing URLs.
- **Feature/no-default:** wire `postgres` as an additive default feature. With the feature absent, compiling must succeed and `backend = "postgres"` must fail with a typed configuration error; `--no-default-features` tests include this refusal. Do not make PostgreSQL a hidden mandatory dependency of SQLite local builds.
- **SQLite-only operations:** route checkpoint/backup/restore/qualification capability checks through the backend; under PostgreSQL, omit/refuse those tasks and commands with explicit messages. Keep `operations/backup.rs` SQLite implementation unchanged for SQLite. Do not silently create an empty SQLite database.
- **Observability:** startup reports backend and schema version (never URL/credentials), pool capacity, and migration result without secrets. Runtime failure diagnostics classify PostgreSQL unavailability/lock/constraint without leaking SQL parameters or secrets.

## 7. Ordered work packages

### Work package A — Driver, adapter, and pool

Intent: establish a reliable PostgreSQL connection/transaction binding behind the contract.

Required changes:

- Add exact-pinned driver/TLS/pool dependencies and feature wiring; verify license/advisory policy and no-OpenSSL preference.
- Implement the PostgreSQL adapter for reads, typed commands, transactions, rollback/cancel, neutral errors, and bounded pool/acquisition timeouts.
- Add adapter integration tests against a disposable PostgreSQL database: connect, migrate baseline, simple typed CRUD, transaction rollback, cancellation release, pool exhaustion timeout, error mapping, unavailable DB fail-closed.

Acceptance evidence: contract suite runs against PostgreSQL through the adapter; cancellation/error tests show no leaked connection or held transaction; secret-redaction tests pass.

### Work package B — Logical schema baseline, parity, and migration authority

Intent: prove one schema authority across both dialects and safe migration execution.

Required changes:

- Generate/check the PostgreSQL baseline from the logical manifest; create PostgreSQL migration assets/checksum ledger and paired future migration layout.
- Implement PostgreSQL migrator advisory lock/checksum/version rules; add empty→head migrate, re-run idempotency, concurrent-migrator serialization, checksum mismatch, version-ahead, and mid-migration rollback tests.
- Extend schema parity introspection/validator for PostgreSQL and run it in tests/CI; cover constraints, indexes, trigger effects, identity/sequence behavior, booleans, timestamps, and null/unique rules.

Acceptance evidence: parity validator passes against both live schemas and fails on deliberate drift; migration tests cover lock/checksum/version/rollback; SQLite checksum inventory unchanged.

### Work package C — Domain contract, concurrency, and backend-sensitive behavior

Intent: prove every ported domain operation works and races correctly on PostgreSQL.

Required changes:

- Execute the full contract suite against PostgreSQL; add multi-connection concurrent session tests for budget holds, admission split, ledger posting/cached balance, credit grant/replay/conflict, plan periods, settlement/finalization/reconciliation, unique constraints, and generated ids.
- Verify time-window/retention/public-stats operations, health/catalog semantics, public read models, sessions/policies/security events, and task persistence against PostgreSQL with expected results; assert public outputs and pagination/ordering remain identical.
- Verify no transaction/connection is held across streaming/provider I/O using existing lifecycle tests/seams.
- Fix dialect-specific behavior in the adapter/operations only; any semantic change to domain rules stops implementation and requires a plan/ADR revision.

Acceptance evidence: dual-backend suite (SQLite + PostgreSQL) green; PostgreSQL concurrent financial tests prove no double-spend/duplicate posting/negative prepaid/lost settlement; public/analytics outputs match SQLite; streaming lifecycle tests pass.

### Work package D — Configuration, feature flag, SQLite-only isolation, tests/CI, docs

Intent: make backend selection operator-visible and fail closed while keeping local builds/test parity.

Required changes:

- Add `[database].backend`, `url_env`, `pool_max_connections`, validation, reload rows, config example/docs, and startup/check-config secret-free diagnostics; test every acceptance/refusal combination including unset env, empty env, invalid pool, and SQLite default unchanged.
- Add `postgres` feature (default-on) and no-default typed refusal; ensure Cargo feature combinations and Clippy/test matrices cover it.
- Gate SQLite checkpoint/automatic backup/restore/qualification by backend capability and add tests/CLI assertions showing PostgreSQL refuses/disables with an explicit message and never creates a local SQLite file.
- Add disposable PostgreSQL test service instructions and CI job/config (ephemeral database/schema, test env variable, no committed secret); make dual-backend tests mandatory in CI. Local focused commands document the env requirement.
- Update operator docs for single-node PostgreSQL config, TLS/least privilege, pool/migration behavior, backup/PITR responsibility, and SQLite-only command boundary.

Acceptance evidence: config/refusal tests cover matrix; no-default Clippy/check/tests pass and PostgreSQL config is rejected without the feature; CI runs dual-backend suite; docs validated; startup/diagnostics contain no secrets.

## 8. Failure, cancellation, restart, contention semantics

- PostgreSQL unavailable at startup: startup fails closed with a typed error; serving never falls back to SQLite or a local file. During serving, connection/transaction failure maps to existing storage-failure responses/errors, rolls back the transaction, and never serves stale local state.
- Pool exhaustion: bounded acquisition timeout returns a classified unavailable/busy error; no request hangs indefinitely; cancellation releases any acquired connection and rolls back.
- Deadlock/serialization failure: adapter maps/retries only as declared by the atomic operation contract, bounded and only when safe/idempotent; financial commands must not be retried outside a fresh transaction that re-checks state. No blind global retry.
- Migration concurrency: advisory lock serializes migrators; checksum mismatch/schema-newer refuses before serving; a failed migration rolls back its transaction and leaves the previous schema intact. Concurrent processes start only after migration lock/head validation.
- Restart: committed PostgreSQL state persists; in-flight streams fail with client disconnect; idempotent reservations/finalization/reconciliation from existing owners apply. No SQLite checkpoint/backup tasks run under PostgreSQL. SQLite backup/PITR/HA is operator-owned.
- Cancellation: dropped future rolls back/releases connection safely; no leaked transaction or lock; no transaction held across upstream stream.
- Contention: atomic commands use declared row locks/conditional updates/unique constraints; concurrent multi-session tests assert invariants; pool sizing and hot-row behavior measured in Milestone 9, not assumed.

## 9. Compatibility and migration

- **SQLite:** unchanged default and behavior; no migration/config requirement; existing databases open as before; SQLite-only commands/tasks still work and their tests stay green.
- **Config:** `[database].backend` defaults SQLite; all new leaves restart-required. `url_env` names an environment variable; setting backend to PostgreSQL with the feature absent or env unset fails closed. SQLite-only leaves are inert under PostgreSQL with a bounded notice, not rejected solely because they remain in an existing file.
- **PostgreSQL data:** new empty database applies the generated baseline and validates checksums/head. No automatic SQLite data import/export or dual write; switching backends requires a separately planned tool. PostgreSQL backup/PITR is operator-owned.
- **Migrations:** future shared schema changes update manifest and ship paired SQLite/PostgreSQL migrations; old migrations are immutable. A binary against a newer PostgreSQL schema fails closed.
- **Commands:** SQLite backup/restore/checkpoint/qualification commands return typed refusal under PostgreSQL; they do not silently no-op or write a file. No HTTP route changes other than existing storage-failure mappings.

## 10. Required tests

- Dual-backend contract suite: same cases on SQLite and PostgreSQL; PostgreSQL connection env documented; mandatory CI service run. Use isolated databases/schemas per test run and serial test execution.
- Schema parity validator tests for both backends, deliberate drift, migration checksum/inventory, empty→head, concurrent migrator lock, mismatch, version-ahead, rollback.
- Concurrency tests with independent PostgreSQL connections for budget hold/release, admission split, ledger posting/cached balance, credit replay/conflict, plan period uniqueness, settlement/finalization/reconciliation, reservation state guards; no fixed sleeps—use observable DB locks/constraints/barriers and bounded timeouts.
- Domain regression suites on PostgreSQL: identity/sessions/registration/policy, billing/budgets, public site/offering/stats, catalog/health/dashboard/retention/task, backup refusal.
- Config/bootstrap/feature tests: SQLite default unchanged, PostgreSQL missing/unset env/invalid pool/unavailable DB refusals, SQLite-only tasks disabled, startup/check-config secret redaction, no-default `postgres` refusal.
- Full default and `--no-default-features` check/Clippy/test matrix, locked release build, `cargo deny`, tooling suite (including raw-SQL guard, schema/manifest guard, reload schema coverage), release doc validator.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<disposable-database-url> cargo test --manifest-path rust/Cargo.toml --test <dual-backend-target> -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
git diff --check
~~~

Do not commit a real database URL or password; the command placeholder is a disposable test environment URL. Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `docs/deployment.md`, `docs/configuration.md`, `docs/backup-restore.md`, `rust/config.example.toml` — backend selection, `url_env` secret rule, pool/migration behavior, SQLite-only command/task boundary, PostgreSQL HA/PITR operator responsibility, TLS/least privilege.
- `architecture/deep-dive-database.md` — PostgreSQL adapter/pool, schema baseline/parity, migration lock/checksum, dialect/trigger behavior, SQLite isolation.
- `AGENTS.md` — database dependency/feature convention and PostgreSQL migration pairing rule if needed; keep the SQLite one-gate invariant accurate for SQLite.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, implementation plan closure/status.

## 13. Acceptance criteria

- `[database].backend = "postgres"` runs a single-node public instance through the shared persistence contract; default SQLite and local behavior/bytes/tests are unchanged.
- PostgreSQL baseline applies from empty under advisory lock with immutable checksums; schema parity passes and deliberate drift fails; future paired migration structure is documented and guarded.
- Dual-backend contract suite and PostgreSQL concurrent-session financial tests pass: no double-spend, negative prepaid balance, duplicate posting/period/credit, lost settlement, or unlocked check-then-act.
- Config/env validation fails closed with secret-free errors; PostgreSQL never falls back to SQLite; SQLite-only backup/checkpoint/restore/qualification commands/tasks are explicitly disabled/refused under PostgreSQL.
- `postgres` feature compiles default-on; `--no-default-features` builds/tests and rejects PostgreSQL config with a typed error. Dependencies pass license/advisory policy and locked release build.
- No multi-instance/cluster feature, runtime/ceiling change, public route/output change, or settlement contract change is introduced. All required checks and CI dual-backend job pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- `public-production` M003, `public-production` M004, `public-production` M005, or ADR-0042 is incomplete/unaccepted;
- a domain module still needs raw SQL/driver access to make PostgreSQL work;
- a PostgreSQL requirement cannot preserve existing SQLite/domain behavior without a schema/policy change;
- no acceptable pure-Rust/TLS driver passes license/advisory/locked-build policy;
- any test requires holding a connection/transaction across streaming/provider I/O or leaking secrets/URLs;
- the change drifts into multi-instance coordination, cluster config, task leadership, or runtime/ceiling changes;
- schema parity/migrations cannot be made deterministic or checked.

## 15. Closure evidence required

- Accepted ADR-0042 reference; dependency/feature diff and `cargo deny`/locked build evidence; raw-SQL guard remains clean.
- PostgreSQL schema baseline/migration/checksum inventory and migration-lock/checksum/parity test results.
- Dual-backend contract suite and PostgreSQL concurrent-session financial test results; domain/public-output parity evidence.
- Config/bootstrap/secret-redaction/no-default refusal/SQLite-maintenance refusal test results; CI dual-backend job result.
- Exact commands run and results (local vs CI truthfully); docs references.
- Plan status, roadmap row, registry row, closure record; confirmation no cluster/runtime/ceiling/public-contract change.

## 16. Handoff notes

Do not add a second set of domain repositories; every dialect difference belongs in the adapter/operation primitive or paired DDL, with the logical contract suite as the gate. Generate the PostgreSQL baseline from the manifest and keep SQLite's v1-v87 chain immutable; never renumber or edit history to make dialects match. Keep `url_env` as an environment variable name and redact driver errors—do not log connection strings or parameters. PostgreSQL support must not become mandatory for local builds; preserve the no-default typed-refusal pattern. Be careful with pool/transaction lifetime around streams and with non-idempotent retry logic around money; deadlocks/serialization failures are handled inside the contract only where safe. Do not add cluster mode or shared coordination here; Milestone 7 builds on this single-node backend, and Milestone 9 measures its scale.
