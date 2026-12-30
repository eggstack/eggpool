# ADR-0042: One shared persistence contract with interchangeable SQLite and PostgreSQL backends

Status: accepted

Date: 2026-12-17

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariant 4)
- `plans/000-long-term-specification.md#5-performance-posture`
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md`

Related decision records:

- `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` (the SQLite
  one-connection/gate/worker topology this record preserves for SQLite)
- `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` (the
  runtime and transport evidence gate; unchanged)
- `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` (no
  runtime or ceiling change is authorized by this record)
- `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md`
  (the multi-instance decision that consumes this backend contract)

Affected subsystem roadmaps:

- `plans/subsystems/public-production-roadmap.md`
- `plans/subsystems/persistence-roadmap.md` (closed boundary reference)
- `plans/subsystems/deployment-capacity-roadmap.md`

## Context

SQLite is the right default for local and on-premise EggPool deployments. It is
embedded, requires no service or administration, keeps one database file that the
existing backup and qualification surfaces understand, and matches the canonical
`local` posture. ADR-0038 deliberately retained its one connection, one
serialized gate, and one worker on WAL/NORMAL. That simplicity is a product
feature, not a limitation to remove.

Public serving at the scale this roadmap targets exposes a different constraint.
SQLite allows one writer and the current runtime exposes one connection behind a
single gate. Every request read, admission check, budget hold, settlement write,
session read, and public page read shares that gate. More importantly, a second
process cannot safely share that single SQLite state: process-local limiters,
caches, and check-then-act transactions would double-spend a member balance,
oversubscribe an instance budget, or diverge across processes. ADR-0039 rejected
scale-out over shared SQLite for exactly that correctness reason.

A repository census at baseline `6f0b158c` shows how embedded the current
SQLite boundary is:

- 51 files under `rust/src` reference `Database`, with roughly 196 `.call(`,
  140 `with_transaction`, 272 `query_row`, 143 `prepare(`, and 305 `.execute(`
  sites and 840 lines containing SQL keywords.
- `rust/src/db/connection.rs` wraps one `tokio_rusqlite` connection behind a
  semaphore and exposes closure-based `Database::call`,
  `call_with_read_kind`, and `with_transaction` APIs whose closures receive
  rusqlite types. Domain modules therefore embed SQL and SQLite assumptions in
  identity, budgets, billing, routing, health, registration, public content, and
  the server/dashboard layers.
- The database carries 87 immutable migrations, about 3,297 SQL lines, 320 CHECK
  constraints, 51 triggers, 31 AUTOINCREMENT columns, 2 WITHOUT ROWID tables, 9
  table-rebuild patterns, `ifnull` unique indexes, `INSERT OR` statements,
  `ON CONFLICT`, and 277 `datetime('now')` occurrences. The checksum ledger is
  `rust/assets/db/migrations/checksums.json`, embedded by `rust/build.rs` and
  validated by `rust/src/db/migrations.rs`.

There is no PostgreSQL dependency today. Adding one is not just a new driver: a
second SQL dialect has different transaction, locking, identity, boolean,
timestamp, upsert, trigger, and DDL behavior, and SQLite's serialized write gate
currently masks several check-then-act races that PostgreSQL will expose under
concurrent sessions.

The operator direction is to keep SQLite for local/on-premise simplicity, move
long-term public concurrency onto PostgreSQL, and avoid maintaining two competing
database implementations. The design question is therefore how to share one
domain and schema authority without pretending that SQLite and PostgreSQL are
syntactically interchangeable.

## Decision drivers

- Keep `local` and on-premise SQLite as the default, with the single
  connection/gate/worker topology unchanged and no service dependency.
- Make PostgreSQL the explicit backend for public deployments that need a shared
  database and concurrent instances.
- Keep one set of domain rules, typed operations, invariants, and behavioral
  tests; do not duplicate business logic or semantics per backend.
- Do not build a SQL transpiler or claim SQLite's serialized writes make
  PostgreSQL race-free.
- Keep SQLite migrations 1-87 immutable and checksum-pinned; never rewrite
  history to obtain a common SQL text.
- Keep secrets out of configuration files; a PostgreSQL connection credential
  comes from the environment through a named variable.
- Keep the backend choice fail closed: a configured PostgreSQL backend that is
  unavailable or unsupported must never silently fall back to local SQLite.
- Preserve the ADR-0039 and ADR-0040 evidence gate: this record changes storage
  capability, not runtime flavour, transport ceilings, or serving guarantees.
- A build without PostgreSQL support must still compile, lint, and test, and
  must refuse a PostgreSQL configuration with a typed error.

## Considered options

### Option A - one typed repository contract, one logical schema authority, two dialect adapters

Define a backend-neutral persistence boundary whose operations are domain
operations (for example a budget hold, a ledger posting, a quota snapshot read,
a session rotation), not ad hoc raw SQL strings. Domain modules depend only on
that contract. The logical schema is stated once in a backend-neutral manifest;
SQLite and PostgreSQL each have a thin adapter that owns connection mechanics,
transactions, DDL/migrations, parameter syntax, and a small set of explicit
dialect primitives where semantics genuinely differ. A shared behavioral
contract suite runs against both backends.

Benefits: one set of business rules and typed operations; one schema vocabulary;
two backend bindings rather than two competing implementations; SQLite stays
simple and local while PostgreSQL supplies concurrent sessions and row locking;
dialect differences are explicit and tested instead of hidden in a translator.

Costs: porting 51 files of embedded SQL is substantial; every backend-specific
schema change needs paired migrations and a parity check; operations that rely
on SQLite's implicit write serialization must be rewritten as atomic commands
with a declared locking or uniqueness guarantee.

### Option B - use SQLite SQL as the canonical source and translate it to PostgreSQL

Write all operations in SQLite SQL and maintain or adopt a translation layer
that rewrites SQL, DDL, and expressions into PostgreSQL.

Benefits: superficially one SQL surface. Costs: syntax translation cannot
preserve semantics. SQLite has no row-level locking, its writer is globally
serialized, `INTEGER PRIMARY KEY AUTOINCREMENT` and `WITHOUT ROWID` have no
direct PostgreSQL meaning, triggers and `ifnull` indexes use different rules,
and `datetime('now')` carries SQLite text-time semantics that do not map
one-for-one to PostgreSQL timestamps. A check-then-act transaction that is safe
only because SQLite holds the single gate can pass the translator and still
double-spend under concurrent PostgreSQL sessions. Building a faithful custom
translator would be a second database project, and translating PostgreSQL down
to SQLite would force row-lock and server assumptions into local SQLite. This is
the opposite of avoiding competing implementations. Rejected.

### Option C - keep two independent backend implementations

Let each backend own a separate set of repositories and SQL, sharing only the
public types.

Benefits: each backend can optimize freely. Costs: business semantics, query
predicates, authorization filters, financial invariants, and bug fixes drift;
every test must be written twice; a new feature can land on one backend only.
This is the competing-implementation outcome the direction explicitly rejects.
Rejected.

### Option D - move every deployment to PostgreSQL and drop SQLite

Use PostgreSQL for local, on-premise, and public deployments.

Benefits: one backend in production everywhere. Costs: every local install needs
a database service, administration, backup, and credentials, contradicting the
canonical local simplicity and the explicit desire to retain SQLite; it also
throws away a tested embedded path without solving anything PostgreSQL uniquely
needs locally. Rejected.

### Option E - keep SQLite only and reject public concurrency growth

Retain the single SQLite gate for every deployment and cap public growth at one
process.

Benefits: no persistence project. Costs: does not meet the public concurrency
goal or provide a safe multi-instance path; leaves SQLite as the throughput
ceiling for all deployments. Rejected for public scale, while retaining SQLite
as the local backend.

## Decision

Adopt Option A.

**The persistence boundary.** EggPool has one persistence contract, owned by the
database layer under `rust/src/db/` (with backend-specific modules under that
boundary). Domain, server, coordinator, routing, billing, quota, and public-site
modules call typed repository operations through that contract and do not
import a driver, open a connection, inspect a database row type, or embed SQL
after the porting milestones close. The contract exposes typed commands, typed
reads, and explicit transaction/command boundaries. It also carries the
operation's concurrency requirement, so a repository operation that checks and
then updates state is one atomic command rather than two caller-visible reads
and writes.

**One logical schema authority.** A machine-checked, backend-neutral logical
schema manifest defines the tables, columns, logical types, nullability,
primary and unique constraints, CHECK constraints, indexes, foreign-key
relationships, and observable trigger effects. Logical types include signed
64-bit integers, UTF-8 text, binary blobs, booleans, UTC timestamps, and JSON
stored as validated text and parsed in Rust; no behavior may depend on a
backend-specific JSON operator or time zone default. The manifest is the single
schema authority:

- SQLite migrations `v1` through `v87` remain immutable, append-only history.
  `checksums.json` and the build-embedded migration list stay authoritative for
  that history.
- A PostgreSQL baseline is generated and checked against the manifest at the
  frozen schema head. PostgreSQL's first migration applies that baseline; later
  migrations are numbered in step with a new SQLite migration, and both carry
  immutable checksums.
- A parity test introspects both live schemas and compares them to the manifest.
  A table or index may be declared backend-specific in the manifest only when no
  shared domain behavior depends on it (for example PostgreSQL-only
  multi-instance lease tables owned by ADR-0043); shared tables and constraints
  must match logically.
- A change to shared schema semantics updates the manifest, adds one SQLite
  migration, and adds the paired PostgreSQL migration in the same change. It
  never edits an existing migration.

**Dialect adapters own only dialect mechanics.** Each backend adapter owns
connections, pooling, transaction handling, parameter syntax, row decoding,
migration execution, identifier/state generation, backend error mapping, and
explicitly documented SQL fragments where syntax or a concurrency primitive
differs. Business decisions and authorization predicates stay in the typed
operation, not duplicated in two repositories. Where one operation needs a
different locking or upsert primitive, the difference is a named backend
capability tested through the same operation contract, not a second semantic
implementation. Automatic SQL text translation is forbidden.

**Concurrency is part of the operation contract.** SQLite's single gate gives
one serialized transaction context; PostgreSQL runs concurrent sessions. Every
operation that can participate in a race must be atomic on PostgreSQL through
row locking (`FOR UPDATE`), a conditional update or delete, a unique constraint
plus conflict handling, or an explicitly serializable transaction. The contract
must name the chosen primitive and its invariant. SQLite implements the same
operation inside its existing single-gate transaction. In particular:

- Budget holds, admission debit, plan consumption, settlement finalization,
  ledger posting and cached-balance maintenance, idempotent grant/credit
  application, period expiry, and top-up delivery ownership are atomic
  operations with uniqueness/idempotency keys enforced by the database. No
  caller reads a balance and later writes a debit outside one command.
- Concurrency and capacity permits are exact for strict limits wherever they
  are enforced; rate-limit buckets state whether they are exact or lease-based
  and preserve their bound across processes.
- Generated identifiers are returned by the contract; no module assumes
  SQLite's `last_insert_rowid()` or rowid ordering.
- Time-bearing operations use explicit UTC semantics. Shared coordination reads
  the database clock so node clock skew cannot create window or rate-limit
  credit; ordinary timestamps are stored as UTC. SQLite `datetime('now')`
  expressions do not leak into shared operation code without a dialect-defined
  equivalent.
- SQLite triggers used for revision bumps, cached balances, and ledger effects
  remain backend-owned mechanisms; the contract verifies their observable
  effects on both backends. Where a PostgreSQL trigger or atomic statement is
  used, it implements the same contract result and passes the same concurrency
  tests.

**Configuration and build capability.** When the PostgreSQL backend is
implemented, the existing `[database]` section gains an explicit backend
choice: `backend = "sqlite"` remains the default, and
`backend = "postgres"` selects PostgreSQL. A PostgreSQL connection URL is
supplied through an environment variable whose name is configured (`url_env`),
never as an inline URL, and never logged. SQLite-only leaves (`path`,
`busy_timeout_ms`, `wal`, `synchronous`, `journal_size_limit`) remain
SQLite-specific and do not silently affect PostgreSQL. Every new database leaf
is restart-required through `config_reload_policy`. PostgreSQL support is an
additive compiled capability enabled in default builds; a build without it,
including `--no-default-features`, still compiles and tests and refuses
`backend = "postgres"` with a typed configuration error rather than falling
back to SQLite. The exact driver and TLS crates are selected during
implementation and must pass `cargo deny`, the locked release build, and the
no-default-features parity gate; pure-Rust TLS is preferred and native OpenSSL
is not introduced.

**Migrations and operations.** SQLite deployment keeps the single
connection/gate/worker and its existing checkpoint, qualification, and backup
surfaces. Under PostgreSQL, the migrator takes a database advisory lock so
concurrent processes cannot race migrations, validates checksums, refuses a
schema newer than the binary, and commits one schema version before serving.
SQLite checkpoint, automatic backup, restore, and SQLite-specific qualification
commands are unavailable under PostgreSQL and must produce an explicit typed
refusal or disabled task notice; PostgreSQL backup, point-in-time recovery, and
high availability are operator-owned. There is no automatic SQLite-to-PostgreSQL
or PostgreSQL-to-SQLite data conversion in this record.

## Consequences

### Positive

- Local and on-premise keep the embedded SQLite simplicity and qualified
  single-gate behavior.
- Public deployments can use concurrent PostgreSQL sessions and multiple
  processes without duplicating routing, authorization, billing, or domain
  logic.
- Concurrency requirements become explicit and testable instead of being an
  accidental byproduct of SQLite's global write lock.
- Schema parity and dual-backend contract tests make drift a guarded failure
  rather than a production surprise.
- No SQL transpiler becomes a second database product to maintain.

### Negative

- Porting embedded SQL is a large change touching many modules, and every
  domain slice must be verified for behavior and performance.
- Two dialect migration chains and small dialect fragments must be maintained
  and tested against the manifest.
- PostgreSQL becomes an operator-managed dependency for public deployments;
  availability, backup, and tuning are no longer single-file concerns.
- Some operations may need deliberate locking or retry semantics that SQLite
  never required; throughput of shared operations must be measured before
  capacity claims.

### Neutral or deferred

- Runtime flavour and transport ceilings remain as ADR-0040 left them. This
  record does not authorize a worker pool, a ceiling change, or a serving
  envelope.
- Multi-instance coordination is not authorized by this record alone; it
  requires ADR-0043 and its shared coordination semantics.
- Database encryption at rest, row-level security, read replicas, connection
  proxies, and automatic data migration between backends are deferred.
- A single-node public deployment may use either backend after implementation;
  PostgreSQL does not by itself imply multiple instances.

## Compatibility and migration

- **SQLite:** existing databases and migrations v1-v87 remain valid. The
  single connection/gate/worker, WAL/NORMAL, backup, and qualification behavior
  stay unchanged. Existing SQLite configurations need no new key.
- **Config:** `[database].backend` defaults to `sqlite`; adding PostgreSQL
  leaves is restart-required. A malformed or unavailable PostgreSQL
  configuration fails startup or the affected operation closed and never opens a
  local SQLite file.
- **PostgreSQL data:** a new database starts empty and applies the generated
  baseline, then subsequent paired migrations. Importing existing SQLite data is
  out of scope and requires a separately planned, tested tool.
- **Migrations:** SQLite's chain is never rewritten. PostgreSQL baseline and
  paired migrations carry their own checksum ledger. Deploying a binary against
  a newer schema fails closed.
- **No dual write:** one configured backend owns all state for an instance.
  There is no shadow write, dual read, or fallback from PostgreSQL to SQLite.

## Security and reliability implications

- Connection credentials live in the environment named by `url_env`, not in
  configuration or command output; errors redact URLs and credentials.
- PostgreSQL connections use TLS where the deployment requires it and a
  least-privilege role; the migrator and serving role separation is an operator
  option documented with the deployment guide.
- Atomic financial operations and unique idempotency keys remain the source of
  truth. SQLite's trigger-maintained cache and PostgreSQL's equivalent must both
  be proven under concurrent sessions, especially for prepaid balance, plan
  periods, credit replay, and settlement finalization.
- A PostgreSQL outage fails closed. The process must not serve from stale local
  state or create a local SQLite file as fallback.
- Connection pool leases are bounded and never held across an upstream streaming
  response. A transaction must finish before the response stream is bridged to
  the client; otherwise a slow stream could exhaust the PostgreSQL pool.
- The schema parity test and immutable migration checksums guard against schema
  drift; the migrator advisory lock guards against concurrent migration.

## Verification

- The persistence contract suite runs identical behavioral cases against SQLite
  and PostgreSQL: logical types, null/unique semantics, generated identifiers,
  time windows, constraints, rollback, conflict/idempotency, triggers, and
  transaction atomicity.
- PostgreSQL concurrency tests run concurrent sessions for every financial and
  capacity-sensitive operation and prove no double-spend, negative prepaid
  balance, duplicate posting/period, lost settlement, or oversubscription.
- Schema parity introspection passes for both backends and fails on a deliberate
  table, column, type, constraint, or trigger-effect drift.
- A fresh PostgreSQL database migrates from empty to head, re-running migration
  is a no-op, a checksum mismatch refuses, and two concurrent migrators serialize
  under the advisory lock.
- Default and `--no-default-features` builds pass check, strict Clippy, tests,
  and the no-default typed refusal of PostgreSQL configuration.
- SQLite's serial suite, migration inventory, backup/checkpoint tests, and
  qualification guards remain green with no database file or schema rewrite.

## Supersession

This record qualifies specification invariant 4 and section 5 only to the extent
that an explicitly configured PostgreSQL backend may use concurrent database
connections for public deployments; SQLite's single connection/gate/worker
invariant remains unchanged, and ADR-0038 remains in force for SQLite. It does
not supersede ADR-0039 or ADR-0040 and does not by itself authorize
multi-instance serving; ADR-0043 must be accepted for that topology.
