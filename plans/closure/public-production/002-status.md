# Public Production Milestone 002 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/002-shared-persistence-contract-and-schema-authority.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-2--shared-persistence-contract-and-schema-authority`

Repository baseline reviewed: `88d449ee` (implementation commit; the plan was written against `6f0b158c`), schema head v87.

Implementation commits or pull requests:

- `88d449ee` — establish the backend-neutral typed persistence contract, the SQLite adapter boundary, the v87 logical schema manifest and its validator, the reusable contract suite, the ownership guard, and the database documentation and agent convention. No schema migration, configuration leaf, PostgreSQL dependency, or runtime behavior change.

## 1. Executive finding

Milestone 002 is closed. The repository now has one typed, backend-neutral
persistence contract under `rust/src/db/contract/` with the existing SQLite
`Database` and `AccountRepository` behind it. Domain callers receive a typed
`Persistence` entry point, typed account operations with declared locking and
concurrency requirements, neutral `PersistenceError` categories, backend
capabilities, and backend-neutral timestamps and half-open windows. They receive
no driver connection, statement, row, or transaction closure.

One logical schema manifest covers the whole v87 schema — 83 tables (including
`_migrations`), 902 columns, 260 checks, 135 explicit indexes, 61 foreign
keys, 15 unique constraints, and 42 triggers — and is validated against the live
SQLite schema through `PRAGMA` and `sqlite_master`. A deliberate manifest
mutation or live drift fails validation. The migration inventory still has 87
entries with head 87 and the embedded checksums still validate.

A reusable contract suite runs every case on SQLite: logical round-trips, unique
conflict, check and foreign-key constraints, commit and rollback, generated
ids, trigger effects, typed account operations, capabilities, and the database
clock. A deliberately broken fixture fails the same suite, proving the suite is
not a tautology. The boundary guard scans modules outside `rust/src/db/` for SQL
and driver imports and fails on a new offender or an increased count while
keeping the 37 unported modules as a shrinking baseline for Milestones 3–5.

No request-path authorization, routing, budget, admission, public page, schema,
migration, configuration leaf, dependency, or runtime/ceiling behavior changed.
The single SQLite connection/gate/worker, WAL/NORMAL, checkpoint/backup, and
streaming bridge are untouched.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A backend-neutral typed persistence contract exists under `rust/src/db/` without exposing driver types to domain modules | `rust/src/db/contract/{mod,error,capabilities,clock,operation,sqlite}.rs` — `Persistence`, `AccountOperations`, `OperationSpec`, `PersistenceError`, `PersistenceCapabilities`, `UtcTimestamp`, `Clock`, `UtcWindow` | pass | `BoxFuture` hides the future implementation; no public signature names `rusqlite` or `tokio_rusqlite` types. `error.rs` is the only contract module that imports SQLite error types to classify them into neutral categories. |
| The SQLite adapter wraps the existing behavior and preserves the single connection/gate/worker, WAL/NORMAL, checkpoint/backup, and error/read accounting | `rust/src/db/contract/sqlite.rs` — `SqlitePersistence::new(&Database)`, `SqliteAccountOperations` delegating to `AccountRepository`; `rust/src/db/contract/sqlite.rs` unit test `sqlite_adapter_serves_typed_accounts_and_rolls_back_failed_transactions` | pass | No new connection, pool, transaction path, worker, or topology was introduced; `database_now` uses `SELECT unixepoch('now')` on the existing gate. |
| Neutral failures classify closed, read-only, not-found, conflict, constraint, busy, migration, unavailable, integrity, and backend causes without changing `DatabaseError` behavior | `rust/src/db/contract/error.rs` — `PersistenceError::from_database_error`, `classify_sqlite`; unit tests `neutral_error_mapping_preserves_closed_read_only_busy_and_migration_categories` and `neutral_error_mapping_distinguishes_conflict_and_constraint` | pass | Unique/PK extended codes map to `Conflict`; check/FK/other constraint codes map to `Constraint`; `DatabaseError` remains intact for existing callers. |
| Backend capabilities distinguish SQLite-local maintenance from shared coordination and expose a database clock | `rust/src/db/contract/capabilities.rs` — `BackendKind::{Sqlite,PostgreSql}`, `PersistenceCapabilities::{sqlite,postgresql}`; `Persistence::capabilities`; `sqlite_contract_exposes_expected_capabilities_and_specs` | pass | SQLite reports `sqlite_maintenance = true`, `shared_coordination = false`, `database_clock = true`; no PostgreSQL adapter exists yet. |
| Time types and half-open windows are backend-neutral and reject an empty range | `rust/src/db/contract/clock.rs` — `UtcTimestamp`, `Clock`, `SystemClock`, `FixedClock`, `TimeError`, `UtcWindow::new`; `fixed_clock_and_utc_window_boundaries_are_explicit` | pass | The window is `[start, end)`; `start >= end` is rejected; the fixed clock advances only by explicit setting. |
| Operations declare read/write/command kind and snapshot-read, serialized-transaction, row-lock, unique-constraint, or optimistic-version concurrency semantics | `rust/src/db/contract/operation.rs` — `OperationKind`, `LockingRequirement`, `ConcurrencyRequirement`, `OperationSpec`, `account_operation_spec` | pass | A check-then-mutate command is declared as one `AtomicCommand` with its locking requirement and named constraints rather than as separate calls. |
| One logical schema manifest covers the v87 schema and validates against live SQLite | `rust/src/db/schema_manifest.rs` — `SchemaManifest`, `validate_live_schema`; `rust/assets/db/schema_manifest.json`; `rust/tests/schema_manifest.rs` — `embedded_manifest_matches_v87_sqlite_schema`; unit test `embedded_manifest_validates_against_live_v87_schema` | pass | Manifest v87: 83 tables, 902 columns, 260 checks, 135 explicit indexes, 61 foreign keys, 15 unique constraints, 42 triggers; validator introspects live SQLite through `PRAGMA` table-valued queries and `sqlite_master`. |
| A deliberate manifest mutation fails validation | `rust/tests/schema_manifest.rs` — `deliberate_manifest_mutations_fail_validation` | pass | Mutating a column, type, check, index, or trigger effect in the embedded manifest produces a reported drift rather than passing. |
| A deliberate live schema drift fails validation | `rust/tests/schema_manifest.rs` — `deliberate_live_schema_drift_fails_validation` | pass | Extra column, dropped index, dropped trigger, and extra table each fail against the manifest. |
| The migration inventory and checksums remain unchanged, and trigger semantics are recorded as observable effects | `rust/src/db/schema_manifest.rs` — unit test `migration_inventory_keeps_v87_head_and_checksums`, `manifest_from_raw`, trigger effect recording; `MigrationRunner::validate_embedded_checksums` | pass | 87 migrations, head 87, checksums unchanged; trigger effects are structured (revision bump, assignment, add-field, timestamp, insert-if-absent) with conditions and the dialect mechanism, not copied SQL. |
| A reusable contract suite covers logical types, constraints, transactions, idempotency, generated ids, time, and trigger effects on SQLite | `rust/tests/persistence_contract.rs` — `ContractFixture`, `ContractCase::ALL`, `run_case`, `sqlite_contract_suite_runs_every_case` | pass | Cases: `LogicalRoundTrips`, `UniqueConflict`, `CheckConstraint`, `ForeignKeyConstraint`, `TransactionCommit`, `TransactionRollback`, `GeneratedId`, `TriggerEffect`, `AccountContract`, `Capabilities`, `DatabaseClock`. |
| A broken adapter fails the same contract suite | `rust/tests/persistence_contract.rs` — `BrokenFixture`, `deliberately_broken_fixture_fails_the_reused_suite` | pass | The broken fixture fails `LogicalRoundTrips`, proving the fixture suite observes adapter behavior rather than only its own fixture. |
| Domain modules add no raw SQL or driver imports; the boundary guard rejects a deliberate violation and list only unported allowances | `tests/tooling/test_persistence_boundary.py` — `ALLOWED_UNPORTED` (37 entries), `test_only_backend_adapters_import_drivers_or_embed_new_sql`, `test_boundary_guard_detects_a_deliberate_new_offender`, `test_boundary_guard_keeps_adapter_use_inside_db` | pass | The scanner reports any module outside `rust/src/db/` that adds SQL/driver use; an increased count or new offender fails; stale entries also fail. |
| Manifest-shape and checksum alignment is guarded and the contract suite is discoverable | `tests/tooling/test_persistence_boundary.py` — `test_schema_manifest_aligns_with_v87_migration_authority`, `test_reusable_contract_suite_is_discovered` | pass | The guard checks the committed manifest against the migration head and checksum inventory and confirms the reusable contract test target exists. |
| Architecture documentation states the contract boundary, schema authority, logical type mapping, concurrency requirement, and migration evolution rules | `architecture/deep-dive-database.md`; `AGENTS.md` persistence boundary convention | pass | The ownership rule, no-raw-SQL rule, single schema source, logical type mapping, and concurrency requirement are documented; no new architecture document was added. |
| No PostgreSQL dependency, operator configuration leaf, schema change, migration, or runtime/ceiling change is introduced | `rust/Cargo.toml`/`Cargo.lock` unchanged; migration v1–v87 and `checksums.json` unchanged; `git show --stat 88d449ee` | pass | The contract names `BackendKind::PostgreSql` and PostgreSQL capabilities as types only; no driver, pool, config key, or adapter exists. |
| Default/no-default checks, strict Clippy, serial suites, tooling tests, Ruff, Pyright, release-doc validation, and whitespace checks pass | Commands in section 4 | pass | All commands ran locally on macOS arm64; no CI job was run for this milestone. |

## 3. Production implementation evidence

- `rust/src/db/contract/mod.rs`: module boundary and re-exports.
- `rust/src/db/contract/error.rs`: `PersistenceError` with `Closed`,
  `ReadOnly`, `NotFound`, `Conflict`, `Constraint`, `Busy`, `Migration`,
  `Unavailable`, `Integrity`, and `Backend`; `from_database_error` and the
  extended-code classifier; unit tests for the mapping categories.
- `rust/src/db/contract/capabilities.rs`: `BackendKind` and
  `PersistenceCapabilities` with SQLite-local maintenance, shared
  coordination, and database clock capability flags.
- `rust/src/db/contract/clock.rs`: `UtcTimestamp`, `Clock`, `SystemClock`,
  `FixedClock`, `TimeError`, and `UtcWindow` half-open range validation.
- `rust/src/db/contract/operation.rs`: `BoxFuture`, `LockingRequirement`,
  `ConcurrencyRequirement`, `OperationKind`, `OperationSpec`,
  `AccountOperation`, `AccountOperations`, `account_operation_spec`, and
  `Persistence`.
- `rust/src/db/contract/sqlite.rs`: `SqlitePersistence` and
  `SqliteAccountOperations` wrapping the existing `Database` and
  `AccountRepository`, with `database_now` through the existing SQLite gate.
- `rust/src/db/schema_manifest.rs`: typed manifest structures, live
  introspection through `PRAGMA` and `sqlite_master`, drift collection,
  `SchemaManifestReport`, `validate_live_schema`, the ignored asset
  regeneration test, and migration-head/checksum alignment.
- `rust/assets/db/schema_manifest.json`: the committed v87 logical schema
  manifest (83 tables, 902 columns, 260 checks, 135 explicit indexes, 61 foreign
  keys, 15 unique constraints, 42 triggers; triggers carry structured effects
  and the `sqlite_trigger` mechanism).
- `rust/src/db/mod.rs`: exports the contract and schema-manifest types.
- Tests: `rust/tests/schema_manifest.rs` (3 tests),
  `rust/tests/persistence_contract.rs` (4 tests),
  `tests/tooling/test_persistence_boundary.py` (5 tests), and the unit tests
  in `rust/src/db/contract/` and `rust/src/db/schema_manifest.rs`.
- Documentation: `architecture/deep-dive-database.md` updated with the contract
  boundary, schema authority, logical type mapping, concurrency requirement,
  migration evolution, and SQLite preservation; `AGENTS.md` adds the
  persistence boundary convention.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test database_compatibility --test schema_manifest --test persistence_contract -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml -p eggpool --lib db:: -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
git diff --check
```

No dependency or feature change landed, so `cargo deny check`, the locked
release build, and `cargo tree` were not run for this milestone.

### Results

All commands ran on macOS arm64 (local verification; no CI run is claimed).

- Formatting and strict Clippy (default and no-default) exited 0; the no-default
  `cargo check` exited 0.
- Focused: `database_compatibility` 15 passed; `persistence_contract` 4
  passed; `schema_manifest` 3 passed; `cargo test -p eggpool --lib db::`
  reported 31 passed and 1 ignored.
- Full workspace serial suite: 130 test binaries reported
  `test result: ok`, 2,122 passed, 0 failed, 3 ignored, exit 0. The one
  ignored test inside `db::` is `regenerate_schema_manifest_asset`, the
  deliberate asset regenerator; the other two ignored tests are the pre-existing
  environment-gated qualifications.
- Tooling: `tests/tooling/` 598 passed, 1 skipped; Ruff format reports 119
  files already formatted; Ruff check reports all checks passed; Pyright reports
  0 errors and 0 warnings; `scripts/validate_release_docs.py` passes;
  `git diff --check` is clean.

No PostgreSQL adapter or concurrent-session execution was exercised in this
milestone; the contract suite runs on SQLite only, and the PostgreSQL run of the
same suite is Milestone 006/009 scope. No live operator-public request was
exercised.

## 5. Invariant review

- Single SQLite connection/gate/worker: the contract and adapter add no
  connection, pool, transaction, or worker path; `SqlitePersistence` delegates
  through the existing `Database`, and `database_now` reads the existing gate.
- WAL/NORMAL, checkpoint, backup, read accounting, and migration/checksum
  behavior: no change; the migration inventory test pins 87 migrations, head 87,
  and valid embedded checksums.
- No schema change: v1–v87 and `checksums.json` are unchanged; the manifest is
  a derived artifact validated against live SQLite, not a second schema source.
- No runtime/ceiling change: no transport, streaming bridge, admission, or
  routing selection code changed.
- No second domain implementation and no dual write: the contract wraps existing
  repository operations (`AccountOperations`), and the only domain adapter is
  the SQLite delegation over the existing repository.
- No SQL transpiler and no raw SQL in domain modules: the contract exposes
  typed methods only; the guard pins the current 37 unported modules as a
  shrinking baseline and rejects any new offender or increased count.
- Public `Database` callers remain compatible: `DatabaseError` and the
  existing repository paths are unchanged; the new `PersistenceError` converts
  from `DatabaseError` without altering its behavior.

## 6. Failure and recovery review

- Constraint and conflict classification: unique/PK violations map to
  `PersistenceError::Conflict`; check, foreign-key, and other constraint
  violations map to `PersistenceError::Constraint`; the contract suite observes
  each category.
- Transactions: `ContractCase::TransactionCommit` and
  `TransactionRollback` prove commit persists and rollback leaves no row; the
  SQLite adapter test also rolls back a failed transaction through the existing
  `Database` path.
- Idempotency/conflict: a duplicate insert is classified as a conflict and
  observed by the suite; no new idempotency key or retry policy was added.
- Generated ids and trigger effects: the suite observes a generated id and a
  trigger-driven revision bump through the manifest-recorded effect.
- Closed/read-only/busy/migration failures: mapped to neutral categories by
  unit tests; no retry behavior changed.
- Restart/recovery: no new stored state, lock, task, or background work; the
  migration checksum inventory and existing startup migration behavior are
  unchanged.
- Cancellation/contention: the contract adds no lock or waiter; all operations
  run through the existing single SQLite gate, and no new contention surface
  exists.
- Malformed input: the validator compares typed manifest structures and live
  SQLite metadata and reports drift; it does not execute manifest SQL.

## 7. Migration and compatibility review

No migration, no schema change, and no stored state. Schema head remains v87
with the 87-entry migration inventory and embedded checksums unchanged. The
logical schema manifest is a derived, checked-in artifact: the ignored
regeneration test rebuilds it from live SQLite, and the live validator fails on
drift or a deliberate manifest mutation. Manifest table scope is `shared`;
trigger scope is `sqlite` with mechanism `sqlite_trigger`, so PostgreSQL
trigger dialect behavior remains for Milestone 006. A schema change in a later
milestone must regenerate the manifest and update its pinned counts in the
Rust test and the tooling guard in the same change.

Backward compatibility: existing `Database` callers and `DatabaseError`
behavior are unchanged; `SqlitePersistence` wraps them. No configuration
leaf was added, so no existing configuration file changes meaning. Rollback is
the reverse code change plus removal of the manifest asset; the database file is
not touched.

## 8. Security review

- No authentication, authorization, route, principal, or operator surface
  changed.
- No secret, credential, prompt, request body, or cache key is stored in the
  manifest, the contract error messages, or diagnostics; the manifest records
  schema metadata only.
- Error categories carry operation name and detail derived from existing errors;
  no new secret-bearing field was introduced, and driver details remain behind
  `PersistenceError::Backend` only where the existing error carried them.
- No new input surface, no new network listener, and no new outbound call. The
  validator reads live SQLite metadata through the existing gate.
- Audit behavior is unchanged; the milestone writes no audit row.
- The boundary guard prevents unported domain modules from gaining new raw SQL or
  driver access outside the adapter boundary.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` states the contract boundary, the
  supply-chain-independent schema authority, the logical type mapping, the
  concurrency requirement, migration evolution rules, and the SQLite
  preservation statement.
- `AGENTS.md` carries the persistence boundary convention: raw SQL/driver
  imports stay inside `rust/src/db/` and the unported allowlist shrinks as
  domains port.
- Guards: `tests/tooling/test_persistence_boundary.py` pins the 37-module
  baseline, manifest/migration alignment, and contract-suite discovery;
  `rust/tests/schema_manifest.rs` and `rust/src/db/schema_manifest.rs` tests
  pin live validation and migration inventory.
- No operator command, configuration key, diagnostic, or recovery procedure
  changed; no secret was added to documentation.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | 37 modules remain in the unported allowance (`billing/*`, `identity.rs`, `coordinator/*`, `public_*`, `operations/*`, and the rest) | The boundary guard intentionally permits their current SQL/driver counts and rejects any increase or new offender; those domains are not yet ported | Ported by `public-production` M003–M005, shrinking the allowance in each milestone |
| low | The manifest validator checks the live SQLite schema only; PostgreSQL trigger/schema parity is not exercised | PostgreSQL dialect parity and trigger behavior cannot be verified before the adapter exists | Run the same live validation and contract suite against PostgreSQL in `public-production` M006 and M009 |
| low | The contract suite ran on SQLite sequentially, not against concurrent sessions | SQLite serialization alone does not prove the declared concurrency requirement for PostgreSQL | Run the contract suite with concurrent sessions against PostgreSQL in `public-production` M006 and M009 |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 002 is closed, and the next dependency may proceed. Its exit
conditions are met: the backend-neutral contract and SQLite adapter exist, the
v87 manifest validates against live SQLite and fails on deliberate mutation or
drift, the reusable contract suite passes on SQLite and fails on a broken
fixture, the migration/checksum inventory is unchanged, the ownership guard
fails on a deliberate violation, the documentation states the boundary and
concurrency rules, and all default/no-default checks and suites pass.

The hard dependency that blocked `public-production` M003 — `public-production`
M002 closure — is satisfied. The registry's blocked-work row for M003 is promoted
to ready in the same commit as this record. The remaining milestones
(M003–M007 and M009) become ready only as their own dependencies close;
M010–M012 remain ready as recorded.

## 12. Registry updates

Applied in the same commit as this record:
`plans/registry.md` moves the public-production detailed M002 row to
`implemented` with this closure record, removes the public-production M002
blocked-work row (none remains), adds the M003 row to the dependency-ready
table, removes the M003 row from the blocked-work table, and adds M002 to the
recently-closed table; the public-production subsystem summary records M002
closed; `plans/implementation/public-production/002-shared-persistence-contract-and-schema-authority.md`
moves its status from `active` to `implemented`;
`plans/subsystems/public-production-roadmap.md` moves the M002 row to
`closed` with this record's path and promotes the M003 row to `ready`.
