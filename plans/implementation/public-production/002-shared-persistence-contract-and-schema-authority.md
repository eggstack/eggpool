# Public Production Milestone 2 — Shared persistence contract and schema authority

Status: blocked

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-2--shared-persistence-contract-and-schema-authority`
- `plans/subsystems/public-production-roadmap.md#4-current-state`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariant 4 remains the SQLite single-gate rule; ADR-0042 qualifies it only for an explicit PostgreSQL backend.
- `plans/000-long-term-specification.md#5-performance-posture` — no runtime or ceiling change is authorized.
- `plans/000-long-term-specification.md#6-non-goals` — no SQL transpiler, no second domain implementation, no dual write.

Applicable ADRs:

- Proposed: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — acceptance is the blocking gate.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite topology preserved.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — runtime/ceiling gate unchanged.

Primary class: infrastructure

## 1. Objective

Create the backend-neutral persistence boundary that future backend work and domain ports use: typed repository operations, explicit transaction/command ownership, a single machine-checked logical schema authority, backend capability and time rules, and a contract-test harness that will run against both SQLite and PostgreSQL. Keep SQLite's current database, schema v87, single connection/gate/worker, and all existing behavior unchanged. No PostgreSQL dependency or operator-facing config changes are delivered by this milestone.

## 2. Why this milestone is blocked

ADR-0042 is proposed and establishes the shared persistence contract, logical schema authority, dialect rules, and build/config direction. The contract shape is a durable architecture decision, so implementation waits for acceptance. After acceptance the work is ready: the current boundary is `rust/src/db/`, the migration inventory and checksum mechanism exist, and this milestone intentionally changes only internal ownership while preserving SQLite behavior.

## 3. Current implementation evidence

- `rust/src/db/connection.rs` owns one `tokio_rusqlite` connection behind a semaphore gate and exposes `Database::call`, `call_with_read_kind`, `with_transaction`, and transaction helpers whose closures use rusqlite types (`rusqlite::Connection`, `Row`, `Error`, `params!`, cached statements).
- `rust/src/db/mod.rs` re-exports the database and migration surface; `rust/src/db/migrations.rs` embeds the canonical migrations and validates checksums; `rust/build.rs` reads `rust/assets/db/migrations/checksums.json` and generates the embedded migration inventory.
- A baseline census found 51 source files using `Database`, roughly 840 SQL-bearing lines overall; 87 immutable migrations, 320 CHECK constraints, 51 triggers, 31 AUTOINCREMENT columns, 2 WITHOUT ROWID tables, 9 table-rebuild patterns, `ifnull` unique indexes, and SQLite-specific time expressions. `rust/src/db/repositories.rs` is already a large shared repository module but still uses rusqlite types and ad hoc SQL; most domain modules embed their own SQL.
- There is no backend abstraction, no schema manifest independent of SQLite migration text, no dual-backend contract suite, and no PostgreSQL dependency.
- `rust/src/db/connection.rs` also owns SQLite-only backup/checkpoint/maintenance operations and qualification feature hooks; these must remain SQLite backend responsibilities and not leak into shared operations.
- Existing tests cover SQLite behavior broadly (`database_compatibility` and the domain suites), but no test can assert schema parity or backend-interchangeable operation semantics yet.

## 4. Invariants that must not regress

- SQLite remains the only backend delivered by this milestone: one connection, one serialized gate, one worker, WAL/NORMAL, unchanged database file format, unchanged schema v87, unchanged backup/qualification behavior, and no new configuration leaf.
- Migrations v1-v87 and `checksums.json` are immutable. No migration is added, renamed, renumbered, or rewritten here.
- Domain modules retain their existing behavior, errors, status codes, persisted values, audit records, and transaction boundaries. This is an internal boundary, not a behavior change.
- Raw driver types and SQL remain allowed inside the SQLite adapter during this milestone, but no new SQL or rusqlite type may enter a domain module; the contract must make future porting possible without a second semantic implementation.
- Secrets, prompts, raw bodies, and cache keys never enter logs, diagnostics, schema documentation, or contract fixtures.
- No new runtime, transport, provider, web, or billing behavior; no transaction held across an upstream stream; no automatic backend fallback.

## 5. Scope

### In scope

- A backend-neutral persistence contract under `rust/src/db/` (types, typed operation traits or command/read interfaces, transaction scope, backend error taxonomy, clock/time abstraction, capabilities such as SQLite-only maintenance and shared-coordination availability).
- A SQLite adapter behind that contract that reproduces the existing `Database` behavior and single-gate ownership; existing callers continue working through the new boundary without semantic changes.
- A logical schema manifest as the single schema authority, with a validator that compares it against the live SQLite schema and supports backend-specific table declarations for later milestones.
- Backend behavior contract test harness and fixture structure, initially running against SQLite only, with cases for logical types, constraints, transactions, idempotency/conflicts, generated ids, timestamps/time windows, and trigger effects.
- Documented migration evolution rules (manifest update + SQLite append-only migration + future paired PostgreSQL migration), and the rule that no domain module embeds SQL or driver types after porting.

### Explicitly out of scope

- Moving domain SQL out of identity, control-plane, money, coordinator, health, catalog, telemetry, or dashboard modules (Milestones 3-5).
- Adding a PostgreSQL driver, connection pool, DDL, migration baseline, or TLS dependency (Milestone 6).
- Adding `[database].backend`, `url_env`, pool, or any operator configuration leaf (Milestone 6).
- Adding multi-instance coordination tables or lease behavior (Milestone 7).
- Any schema change, migration, data backfill, optimization, or SQLite topology change.
- Building a generic query builder, ORM, or SQL translator.

## 6. Required production changes

- Define the backend-neutral contract under `rust/src/db/`:
  - A typed storage entry point and transaction/command boundary that can run reads/writes without exposing a driver closure, statement, or row type to domain modules.
  - Domain-operation typed methods or operation modules that own validation, authorization predicates, transaction behavior, and concurrency requirements; the contract must not degrade into a raw `execute(sql, params)` pass-through that forces callers to carry SQLite assumptions.
  - Backend capability flags (for example SQLite maintenance/backup, shared coordination availability) and a clock/time source seam. Shared coordination uses a database clock; ordinary timestamps use explicit UTC semantics. The seam must allow later PostgreSQL primitives without a second business-logic path.
  - A neutral error type that preserves existing caller-visible mapping (not found, conflict/unique, busy/locked, closed, migration failure, etc.) while backend adapters own driver error translation.
- Refactor `rust/src/db/connection.rs` into the SQLite adapter inside the boundary while keeping the single `tokio_rusqlite` connection, semaphore gate, WAL/NORMAL setup, busy timeout, read-kind metrics, checkpoint, backup, and maintenance operations. Existing `Database` call sites may initially route through compatibility wrappers, but newly added code must use the contract and drivers must not leak further.
- Add the logical schema manifest under `rust/assets/db/` (or an equally canonical owned asset checked by build/test) and a validator:
  - Cover tables, columns, logical types, nullability, primary keys, unique constraints/indexes, CHECK constraints, foreign-key relationships, and observable trigger effects; record backend scope (shared vs backend-specific) so later PostgreSQL-only coordination tables can be declared without weakening shared parity.
  - Derive or verify the SQLite side against the actual schema at v87 using introspection/PRAGMA/DDL parsing with explicit, testable normalization; do not hand-copy a manifest that is never compared to reality.
  - Keep logical types backend-neutral: signed 64-bit integers, text, blob, boolean, UTC timestamp, JSON-as-text parsed in Rust. Document mapping expectations for SQLite now and PostgreSQL later.
- Define the contract-test harness:
  - A backend fixture interface plus a reusable suite that executes the same cases against a configured backend; initially only the SQLite in-memory/isolated file fixture runs.
  - Cover value round trips and null/empty-string distinctions, boolean representation, UTC time and window boundaries, integer bounds, text/blob fidelity, unique/check/foreign-key constraints, generated ids, transaction commit/rollback, conflict/idempotency, and trigger-maintained effects.
  - Make the harness ready to be parameterized by a future PostgreSQL backend without copying assertions.
- Document and guard the rules:
  - A module ownership rule: domain modules call typed operations; only backend adapter modules may import a database driver or embed dialect SQL once the porting milestones complete.
  - A migration rule: future shared schema changes update the manifest and add an append-only SQLite migration plus a matching PostgreSQL migration under ADR-0042; existing migrations never change. No schema change lands in this milestone.
  - A concurrency requirement: every operation that checks and then mutates state must be one atomic command with a declared locking/constraint requirement for PostgreSQL. The contract must expose enough structure to implement this in Milestone 4/6 rather than forcing caller-side read-then-write.
  - Add a focused tooling/Rust guard that fails if new SQL/rusqlite imports are added outside `rust/src/db/` (with an explicit allowlist for unported modules that shrinks in Milestones 3-5; or a census check asserting the boundary count) so the boundary does not erode.
- Do not change `rust/src/config.rs` or add operator-visible configuration; keep all behavior through the existing `Database` construction path.

## 7. Ordered work packages

### Work package A — Contract shape and SQLite adapter boundary

Intent: create one typed persistence boundary and prove the SQLite adapter preserves every existing behavior.

Required changes:

- Define the contract types/traits and neutral error/capability/clock seams under `rust/src/db/`; keep the exact module split an implementation choice but make ownership clear: contract in one set of modules, SQLite adapter in another.
- Wrap the existing connection/gate/transactions/maintenance behind the SQLite adapter; provide compatibility delegations for existing `Database` callers so this milestone does not require a big-bang port. Do not allow new domain code to call rusqlite types through compatibility wrappers.
- Preserve read-kind accounting, busy/locked classification, transaction rollback/error mapping, WAL/NORMAL, checkpoint/backup behavior, and qualification hooks exactly.
- Add unit tests for the neutral error mapping and transaction rollback/commit, and a guard preventing new driver imports/SQL outside the allowed boundary.

Acceptance evidence: a representative existing domain operation runs through the contract with byte/row-identical results; existing DB/lifecycle tests pass; `rust/src/db/` remains the only file set importing rusqlite/rusqlite types (allowlisted unported modules are unchanged and the guard fails on a new offender).

### Work package B — Logical schema manifest and validator

Intent: make one schema vocabulary the authority before any second dialect exists.

Required changes:

- Establish the machine-readable logical schema manifest and backend-scope tagging; represent every v87 table, column, logical type, nullability, key/unique/check/foreign-key/index constraint, and observable trigger effect. Trigger semantics may be recorded as behavioral expectations plus dialect-owned mechanism, not as copied SQLite trigger SQL.
- Build a validator that introspects the live SQLite schema and compares it to the manifest with documented normalization; fail closed on missing/extra columns, type drift, constraint/index drift, or untagged tables. Include a deliberate-mutation test proving the validator fails on drift.
- Add a guard verifying migration checksums and the manifest head stay aligned; no migration is added.
- Record the logical-type mapping table and backend-specific-table rule in the architecture documentation.

Acceptance evidence: validator passes current v87 schema; tests fail on a deliberate column/type/constraint/index/trigger-effect mutation; checksum inventory test passes unchanged; manifest includes no secret or runtime data.

### Work package C — Contract test harness and backend parity checklist

Intent: make backend behavior testable once, not twice.

Required changes:

- Build the backend fixture/test harness and a reusable contract suite over it; run it with the SQLite adapter.
- Write cases for every logical type, null/empty semantics, booleans, UTC/timestamp window boundaries, integer bounds, text/blob round trips, generated identifier retrieval, unique/check/foreign-key enforcement, transaction rollback/commit, idempotent/conflict operations, and trigger effects.
- Include concurrency-relevant operation cases that assert the contract's atomic result shape; document that SQLite serialization alone is not proof for PostgreSQL and that Milestone 6 must run the same cases with concurrent sessions.
- Document a short parity checklist for Milestone 6: every manifest table, every trigger effect, every timestamp/time-window rule, idempotency/unique constraint, locking requirement, generated id, and error mapping.

Acceptance evidence: arbitrary subset of the contract suite runs through the SQLite fixture cleanly; a deliberately broken fixture/adapter causes a failure; cases are independent of SQLite text formatting where behavior is logical; no driver types appear in suite assertions beyond the fixture boundary.

### Work package D — Migration evolution rules, guards, and docs

Intent: make the next schema change and the next backend safe without inventing a second authority later.

Required changes:

- Document and guard how a shared schema change will update the manifest and paired SQLite/PostgreSQL migrations; define the baseline rule for PostgreSQL at v87 and the backend-specific table scope rule. Do not create the PostgreSQL migration now.
- Add/update tooling checks: owner guard for raw SQL/driver imports, schema manifest/checksum alignment, and contract suite discovery. Keep tests serial where they touch shared state.
- Update `architecture/deep-dive-database.md` with the contract boundary, schema authority, logical type mapping, concurrency requirement, and SQLite preservation; update `architecture/overview.md` review index only if a new architecture document is added. Do not update operator docs with PostgreSQL config yet.

Acceptance evidence: guard fails on a deliberate raw-SQL/driver-import violation outside the boundary; schema/checksum guard passes; architecture documentation reviewed against the implementation; no operator-facing config or behavior changed.

## 8. Failure, cancellation, restart, contention semantics

- No new persisted state or asynchronous work. Failure of the manifest validator or contract test fails development/CI gates, not production startup; production still runs the existing v87 SQLite migration/connection path.
- SQLite transaction rollback, busy handling, and shutdown behavior stay owned by the existing connection adapter and unchanged.
- The contract's transaction/command object cannot outlive its backend transaction scope; a canceled future drops it and must roll back or release the SQLite gate exactly as current `Database::call`/`with_transaction` does.
- No new locking is added; the guard and interface must prevent future callers from smuggling a read-then-write sequence through separate calls. Contract shape documents atomic command boundaries.
- Restart loses nothing new because no persisted format or schema changes. SQLite checkpoint/backup remain SQLite adapter responsibilities.

## 9. Compatibility and migration

- **Database file/schema:** unchanged v87; no migration added; old files open identically.
- **Configuration:** unchanged; no new leaves; reload classification unchanged.
- **Callers:** existing `Database` APIs may remain as compatibility wrappers during porting; their semantics, error types/mappings, and single-gate order are preserved. Internal Rust APIs may change in the compatibility layer, but no external HTTP/CLI/API behavior does.
- **Migration authority:** SQLite chain remains immutable; the logical manifest is additive and checked against it. PostgreSQL is not implemented yet; no data migration exists.
- **Rollback:** removing this milestone's internal layer returns to the current `Database` implementation without touching the database file.

## 10. Required tests

- Existing focused DB tests: `cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1`.
- New focused contract/schema tests (target names chosen at implementation time, for example `persistence_contract` and `schema_manifest`): run with `cargo test --manifest-path rust/Cargo.toml --test <target> -- --test-threads=1`.
- Lib tests for `rust/src/db/` error mapping, transaction scope, rollback, and migration inventory: `cargo test --manifest-path rust/Cargo.toml -p eggpool --lib db:: -- --test-threads=1`.
- Tooling guard tests (new/updated schema/import guard); run `uv run pytest tests/tooling/ -q --tb=short`.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
git diff --check
~~~

Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `architecture/deep-dive-database.md` — contract boundary, schema authority, logical types, concurrency requirement, SQLite-preservation statement, migration evolution rules.
- `architecture/overview.md` — review index entry only if a new architecture doc is added.
- `AGENTS.md` — only if a new invariant/owner convention is needed for the persistence boundary; do not weaken the one connection/gate/worker statement.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, implementation plan closure/status on completion.

## 13. Acceptance criteria

- A backend-neutral typed persistence contract exists under `rust/src/db/` and the SQLite implementation sits behind it while preserving the single connection/gate/worker, WAL/NORMAL, checkpoint/backup, error/read accounting, and all existing behavior.
- No domain module adds SQL or driver imports in this milestone; the boundary guard fails on a deliberate violation and lists only unported-module allowances that later milestones will remove.
- One logical schema manifest covers the v87 schema and is checked against the live SQLite schema; deliberate drift fails; migration/checksum inventory is unchanged.
- A reusable contract suite runs on SQLite and covers the logical types, constraints, transactions, idempotency/conflicts, generated ids, time, and trigger effects.
- Migration evolution and concurrency-requirement rules are documented; no PostgreSQL dependency, config leaf, migration, or multi-instance behavior is introduced.
- Default/no-default checks, strict Clippy, serial suites, tooling tests, ruff, pyright, and `git diff --check` pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- ADR-0042 is not accepted or its contract/schema authority is materially changed;
- preserving existing behavior would require a schema change or migration;
- the contract would have to expose raw SQL or driver types to domain modules to express existing operations;
- the schema manifest cannot represent an existing constraint/trigger effect without loss (document the gap and revise before proceeding);
- a SQLite topology, backup, checkpoint, or qualification behavior would change;
- a PostgreSQL dependency or operator config leaf is introduced before Milestone 6;
- implementation drifts into porting domain modules or designing a SQL translator.

## 15. Closure evidence required

- Contract and SQLite adapter diff summary; ownership guard demonstrating only adapter modules import drivers/SQL after allowance tracking.
- Schema manifest plus validator output; deliberate-drift failure evidence; migration checksum inventory unchanged.
- Contract suite results and coverage list; SQLite regression and DB compatibility results.
- Documentation references for contract, schema authority, migration rules, concurrency requirement.
- Exact commands run and results (local vs CI truthfully); confirmation no config, schema, behavior, or dependency change.
- Final plan status, roadmap row, registry row, closure record.

## 16. Handoff notes

This milestone is a seam, not a rewrite of the domain. Keep the contract domain-aligned: a generic raw-SQL interface would force every domain module to keep SQL and sabotage Milestones 3-5. Do not attempt to port callers yet; the next milestones do that by domain with their own tests. Preserve the existing migration and checksum mechanism exactly; do not create a parallel SQLite schema source that can drift. Trigger semantics are observed effects, not SQL-text equality. Avoid adding a new architecture document unless necessary; update `architecture/deep-dive-database.md` and the review index only if a split is warranted. Do not add PostgreSQL config or dependencies until Milestone 6, and do not leak the planned backend into operator-visible behavior.
