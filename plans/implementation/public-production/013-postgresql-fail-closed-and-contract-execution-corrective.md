# Public Production Milestone 13 — PostgreSQL fail-closed execution and persistence contract corrective

Status: implemented

Repository baseline: `6c6913b8` (branch
`feat/auto-20261217-281a7a49`), schema head v88. This milestone claims no
migration and no schema change.

Corrective pass over:

- `plans/implementation/public-production/004-port-money-budget-and-admission-persistence.md`
- `plans/closure/public-production/004-status.md`
- `plans/implementation/public-production/005-port-public-telemetry-health-and-read-model-persistence.md`
- `plans/closure/public-production/005-status.md`
- `plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md`
- `plans/closure/public-production/006-status.md`
- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md`
- `plans/closure/public-production/007-status.md`

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-13--postgresql-fail-closed-execution-and-persistence-contract-corrective`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` —
  fail-closed deployment prerequisites, explicit PostgreSQL without a SQLite
  fallback, one schema authority, strict transactional money, and no secrets in
  diagnostics.
- `plans/000-long-term-specification.md#4-protocol-and-compatibility` — no
  public request shape, status, or terminal-evidence behavior changes.
- `plans/000-long-term-specification.md#6-non-goals` — no SQL transpiler, no
  second storage architecture, and no unmeasured runtime or transport claim.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`
  — one persistence contract, one schema authority, backend adapters own SQL
  dialect, check-then-mutate commands are atomic, and paired migrations are
  mandatory.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md`
  — fail closed on database outage or configuration/schema mismatch, use
  database time for shared coordination windows, and never fall back to local
  SQLite or stale state.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` —
  SQLite keeps one connection, one serialized gate, one worker, and WAL/NORMAL
  unchanged.

Primary class: infrastructure

## 1. Objective

Close four correctness gaps left by M004–M007:

1. A PostgreSQL deployment config accepts a TCP connection that disables TLS or
   permits silent plaintext fallback, and the database owner exposes no shared
   validation interface; the runtime `check-config` path parses the URL itself
   (M016 owns moving that call site behind the interface).
2. The server entry points do not all run migrations before coordination state
   or leases are created or used.
3. PostgreSQL-dependent tests silently return when the database URL is absent,
   and the PostgreSQL CI job does not run an explicit `--ignored` selection
   that excludes subprocess-only helpers.
4. Operation locking declarations are metadata checked only by the contract
   suite; the production transaction path does not consume them, and the
   PostgreSQL concurrency suite does not witness every locking class.

M013 also supplies two shared interfaces the later corrective plans consume:

- the one PostgreSQL URL/configuration validation owner in the `db/` adapter;
- the one synchronous database-clock UTC bound helper used inside SQL
  transaction closures.

It makes the selected UTC bounds explicit in the dashboard and operator time
windows. It does not change financial settlement, replay keys, or hold expiry;
M015 consumes the helper for those. It does not change leadership, finalization,
personal-upstream boundaries, the `runtime.rs` `check-config` call site, the
tooling guard's architecture correction, the changelog, or capacity permits.

## 2. Why this milestone is ready

M004–M007 are closed, ADR-0042 and ADR-0043 are accepted, and there is no hard
closed-milestone dependency. M013 defines the PostgreSQL validation interface
and UTC database-clock helper contract that M015 and M016 consume; those plans
must not add a second owner. M014, M016, and M017 are separate bounded
correctives, and M009 stays blocked on representative hardware.

### Why earlier verification missed it

- `rust/src/db/postgres.rs:123-160,275-287` parses a URL into
  `tokio_postgres::Config` and builds a Rustls connector, but never inspects
  the resolved host kind or `sslmode`. The driver's default is `prefer`, which
  can fall back from TLS to plaintext. The local PostgreSQL tests connect with
  a URL that does not exercise a refused TCP plaintext mode. The runtime
  `check-config` path at `rust/src/runtime.rs:3212-3255` repeats
  `parse::<tokio_postgres::Config>()` (M016 owns that call-site move), so
  `check-config` tests only URI syntax, not TLS policy.
- `rust/src/server/mod.rs:1138,1178` migrates before coordination in
  `run_with_digest`, while `serve_listener` at `:1432,1438` starts
  coordination before migration and `serve_listener_with_inference` at `:1543`
  has no migration call. The entry-point tests did not inject a migration
  failure across all three paths.
- `rust/tests/persistence_contract.rs:2833-2838,2902-2913`,
  `rust/tests/postgres_concurrency.rs:115-126,233`,
  `rust/src/coordination/postgres_tests.rs:45-52,73,95-97`,
  `rust/tests/multi_instance.rs:70-80`, `rust/tests/postgres_migrations.rs:206,216,583`,
  and `rust/tests/schema_manifest_postgres.rs:246,253` return silently when
  `EGGPOOL_TEST_POSTGRES_URL` is absent (or, for `multi_instance`, only panic
  when `CI` is set). `.github/workflows/ci.yml:91-105` sets the URL but runs
  the targets without `--ignored`, so an ignored subprocess worker is never
  selected as a standalone run and the suite can report a green result without
  proving which PostgreSQL tests ran.
- `rust/src/db/contract/operation.rs:12-60` declares locking and concurrency
  requirements, and `rust/tests/persistence_contract.rs:2450-2545` checks only
  their metadata. `rust/src/db/connection.rs:1344,1400-1450` accepts
  `TransactionKind` but does not accept or validate an `OperationSpec`; the
  PostgreSQL concurrency cases at `rust/tests/postgres_concurrency.rs:47-89,189-260`
  call domain functions directly. Passing tests therefore did not establish
  that a production command entered through its declared locking contract.
- `rust/src/db/domains/dashboard.rs:116-118,163,496-498,575-577,707-717,780-784,824-834,867-871,916-964,989-1032,1065-1104,1125-1146-1148,1172-1177`
  and `rust/src/db/domains/operator.rs:787-826` evaluate `datetime('now')`
  repeatedly in one query and use implicit current time for both bounds. A
  boundary crossing can make one result use two clock values; no test pins a
  single bound. Private helpers in `usage.rs:15-17` and `retention.rs:67-69`
  show the same time source without a shared synchronous interface.

## 3. Current implementation evidence

At `6c6913b8`:

- `rust/src/db/postgres.rs:123-160` parses the connection URL, builds TLS
  once, and opens the pool without checking `sslmode` or the resolved host
  type. `docs/deployment.md:416-425` says a TCP PostgreSQL connection
  requires a WebPKI-chained certificate and only a Unix socket may use
  `sslmode=disable`; the code does not enforce that contract.
- `rust/src/runtime.rs:3212-3255` checks a PostgreSQL URL with
  `tokio_postgres::config::Config` directly (M016 owns moving this call site
  behind the M013 validation interface). The persistence boundary guard
  `tests/tooling/test_persistence_boundary.py:16-35,48-69` scans quoted SQL
  and `rusqlite`/`tokio_rusqlite`, but does not include `tokio_postgres` or
  SQL assembled from raw strings, `concat!`, `format!`, or string addition
  (M016 owns the scanner rewrite).
- `rust/src/server/mod.rs:1138` migrates before `run_with_digest` reaches
  coordination; `:1432,1438` starts coordination before migration in
  `serve_listener`; `:1543` starts coordination in
  `serve_listener_with_inference` without running migrations.
- The PostgreSQL-gated tests and the CI job have the silent-return and
  `--ignored` gaps cited in section 2. The CI job's `test -n` only proves the
  variable is set; it does not prove the ignored gates or helper filtering.
- `OperationSpec` is declared in `rust/src/db/contract/operation.rs:12-60` and
  its metadata is checked in `rust/tests/persistence_contract.rs:2450-2545`.
  `rust/src/db/connection.rs:1344` uses `TransactionKind::Other`, and the
  PostgreSQL transaction branch at `:1400-1450` never consumes an operation
  spec or checks a lock primitive before commit.
- `rust/src/db/contract/clock.rs` defines `UtcTimestamp`, `UtcWindow`, and
  `Clock`, and `Persistence::database_now` exists at
  `operation.rs:127-129`; there is no shared synchronous helper callable with
  `&mut sql::Connection` inside a transaction closure. The dashboard and
  operator SQL sites listed above use repeated `datetime('now')` expressions.
- `rust/assets/db/postgres/087_postgres_baseline.sql:1-43` supplies the
  SQLite-shaped `datetime`/`unixepoch` compatibility functions, so a single
  `SELECT unixepoch('now')` through the existing facade is portable to both
  backends without a new dialect transpiler.

## 4. Invariants that must not regress

- PostgreSQL URLs remain environment-only; no URL, user info, host address,
  credential, or raw environment value appears in an error, log, diagnostic,
  or `check-config` output. A validation error may name the configuration key
  or environment variable name, never its value.
- A TCP PostgreSQL host never uses `sslmode=disable` and never silently falls
  back to plaintext. The default/`prefer` behavior is refused for TCP unless
  the connector is configured to require TLS without plaintext fallback. Only
  a Unix-socket host may use `sslmode=disable`. The existing Rustls provider
  and WebPKI roots remain; no OpenSSL or new certificate source appears.
- Every server entry point opens or receives the database, validates and runs
  migrations, and only then creates coordination state, acquires leases, starts
  background tasks, or serves. `run_with_digest`, which owns its bind, also
  binds the listener only after migration; the caller-owned
  `serve_listener` and `serve_listener_with_inference` receive an
  already-bound listener and drop it unused on failure. A migration or schema
  failure fails closed before those effects and never falls back to local
  SQLite.
- PostgreSQL tests have explicit ignored or explicit required-run semantics.
  No test returns success merely because the URL is unset. A run selected by
  `--ignored` with a missing URL fails with a message naming
  `EGGPOOL_TEST_POSTGRES_URL`. Subprocess-only helpers are never run
  standalone by a CI or closure command.
- The operation catalog is the single source of locking/concurrency
  declarations. A production command either consumes its spec or is refused
  before commit; metadata-only validation is not acceptance. The contract must
  not invent a second locking vocabulary or claim a lock the backend does not
  enforce.
- Single mode and SQLite keep their one connection, one serialized gate, one
  worker, and WAL/NORMAL behavior. No transaction or lock is held across
  provider, stream, or file I/O. No SQL transpiler is added.
- One logical dashboard/operator query or result computes one database UTC
  instant and uses explicit half-open bounds; a node-local wall clock never
  substitutes for the database clock. M015's financial hold, settlement, and
  replay semantics are untouched here.
- No schema, migration, configuration leaf, public route, response field, or
  runtime/transport ceiling changes in M013. Strict Clippy remains
  `-D warnings`, and every Rust test command runs serially.

## 5. Scope

### In scope

- `rust/src/db/postgres.rs`: one secret-free URL/TLS validation interface,
  called by `Database::open` and exported for M016's `check-config` consumer.
- `rust/src/server/mod.rs`: shared startup ordering for `run_with_digest`,
  `serve_listener`, and `serve_listener_with_inference`, plus migration
  failure injection and listener/lease-absence assertions.
- PostgreSQL-gated test files and their helper functions, plus
  `.github/workflows/ci.yml`: explicit ignored semantics, required URL
  failure, `--ignored` runs, and exact subprocess-helper filtering.
- `rust/src/db/contract/operation.rs`, `rust/src/db/connection.rs`,
  `rust/src/db/sql.rs`, `rust/tests/persistence_contract.rs`, and
  `rust/tests/postgres_concurrency.rs`: production consumption of operation
  specs and PostgreSQL witnesses for each locking class.
- `rust/src/db/contract/clock.rs` and the dashboard/operator domain query
  call sites: one shared synchronous `database_utc_now` helper and explicit
  UTC bounds for every window expression.
- Tooling guards and tests for PostgreSQL test gating, SQL clock
  expressions, and transactional contract; `docs/deployment.md` and the
  affected architecture paragraphs; and a future closure record.

### Explicitly out of scope

- Financial settlement, replay-key account scoping, hold-expiry predicates,
  paired migrations, and schema-manifest v89 work owned by M015.
- Leader epoch/fence propagation, finalization handoff, convergence evidence,
  and personal-upstream wording owned by M014.
- The boundary guard's broader scanner rewrite, the `runtime.rs::check_config`
  call-site move and its driver-import removal, production `sql::Connection`
  versus typed-contract documentation correction, M012 ignored-count
  corrective record, and changelog correction owned by M016.
- Capacity-permit production wiring owned by blocked M017.
- Public PostgreSQL TLS termination, PostgreSQL HA/backup/PITR, provider
  transport, runtime flavour, transport ceilings, and public disclosure.
- Rewriting or editing any historical closure record, migration 087, or an
  already-applied SQLite/PostgreSQL migration.

## 6. Required production changes

**PostgreSQL validation owner.** In `rust/src/db/postgres.rs`, expose one
validation interface that parses a URL with the existing driver config and
returns either a validated config or a typed secret-free error. It must inspect
the resolved host type and TLS mode before any pool or connection is created:

- a TCP host with `sslmode=disable` is refused;
- a TCP host with the default/`prefer` mode is refused because it may fall
  back to plaintext;
- a TCP host using a TLS-requiring mode accepted by the existing Rustls
  connector is allowed;
- a Unix-socket host may use `sslmode=disable`;
- malformed URLs, unsupported modes, and missing host information are refused;
- error text names the requirement or environment-variable/config key and
  never includes the URL, user, password, host address, or certificate
  detail.

`Database::open` must call this interface before constructing TLS or the pool.
Export the interface so M016 can move `runtime.rs::check_config` behind it and
map its failure to the existing validation exit; M013 does not edit
`runtime.rs` or the boundary guard. The validator owns URL/TLS policy for a
supplied URL value; the runtime keeps its env-not-set, empty, and non-Unicode
handling, and M016 preserves that behavior when it consumes the interface.

**One startup order.** In `rust/src/server/mod.rs`, factor one startup
sequence used by `run_with_digest`, `serve_listener`, and
`serve_listener_with_inference`: open or receive the database and validate
and run the migration runner before constructing coordination ports,
acquiring a node or leader lease, starting background tasks, or serving.
`run_with_digest` owns its bind and binds only after migration; the
caller-owned listener variants receive an already-bound listener. A
migration failure, checksum failure, or version-ahead refusal returns
before those effects and drops a supplied listener unused. Preserve the
existing entry-point behavior after the ordering point.

**Explicit PostgreSQL test gating.** In the PostgreSQL-gated test files named
in section 2, replace the silent URL-absent return (and the CI-only
`multi_instance` panic) with an explicit ignored test contract:

- Each PostgreSQL-dependent test is marked ignored with a reason naming
  `EGGPOOL_TEST_POSTGRES_URL`, so the default suite reports it in the ignored
  count rather than as a passed test.
- A selected ignored test obtains its URL through a helper that panics with a
  clear message naming `EGGPOOL_TEST_POSTGRES_URL` when the variable is absent
  or empty. A subprocess worker obtains the parent-provided scoped variable
  and panics when invoked without it.
- Subprocess-only workers remain ignored and are invoked only by their parent
  test. Centralize their exact names so CI and closure commands can exclude
  them by exact name.
- `.github/workflows/ci.yml` sets `EGGPOOL_TEST_POSTGRES_URL` as it does now
  and runs each PostgreSQL-gated target with `--ignored --test-threads=1`,
  excluding the subprocess-only helpers. The workflow must fail if the URL is
  absent; a missing URL must not turn an `--ignored` selection into a green
  run.
- Add a tooling guard that checks the known PostgreSQL test files and the
  workflow: no gated test silently returns on an absent URL, every required
  gate has an `--ignored` invocation, the URL is set in that job, and every
  parent-invoked helper is excluded from the standalone selector.
- Leave the intentionally manual non-PostgreSQL ignored tests (the Ollama
  embedding test and the manual dashboard query-plan test) ignored for their
  existing reasons; do not include them in the PostgreSQL `--ignored` job.

**Executable operation contract.** Make the production command path consume
the catalog declaration rather than only check it in tests:

- Add one checked transaction entry (or extend `sql_with_named_transaction`)
  that receives the `OperationSpec` or its stable operation id and resolves it
  from the one catalog. A write or command without an `AtomicCommand` spec is
  refused before commit; a read spec cannot enter a write transaction.
- Make each locking class executable and observable: `RowLock` must acquire a
  row lock through an adapter-owned primitive on PostgreSQL; `UniqueConstraint`
  must use a unique index/constraint or conflict-aware write; `OptimisticVersion`
  must compare the version and check the effected-row count; a
  `SerializedTransaction` declaration must be backed by a real single-statement
  atomicity, a row lock, a unique constraint, or a serializable conflict
  mechanism. A plain PostgreSQL transaction is not by itself proof of
  serialization for a multi-statement check-then-write command.
- Refuse a transaction whose execution does not satisfy the declared minimum
  primitive before commit. Keep existing transaction rollback/cancellation
  behavior. Do not hold a database transaction or row lock across provider,
  stream, or file I/O.
- Audit the existing operation catalog against the actual PostgreSQL mechanism
  for every write/command operation; correct a wrong spec or implementation
  in the same change rather than weakening the guard. Keep `TransactionKind`
  as the existing SQLite qualification attribution; it is not a substitute
  for `OperationSpec`.

**PostgreSQL concurrency witnesses.** Extend `rust/tests/postgres_concurrency.rs`
and the contract suite so every locking class has a real PostgreSQL witness
through the production checked transaction entry, not only a direct domain
call or metadata assertion. Keep the existing financial race cases (double
posting, conflicting replay, insufficient funds, shortfall durability, plan
period uniqueness, hold release, settlement replay, reservation release, and
personal grant uniqueness) on the same production path. Use independent
connections, observable row-lock or constraint barriers, and bounded timeouts;
never use fixed sleeps or yield-count loops. A witness must fail if the
corresponding locking primitive is absent.

**One UTC database-clock bound.** In `rust/src/db/contract/clock.rs`, add one
shared synchronous helper callable inside `sql_transaction`:

- `database_utc_now(connection: &mut sql::Connection<'_>) -> Result<UtcTimestamp, sql::Error>`
  executes exactly one `SELECT unixepoch('now')` through the backend-neutral
  facade and returns an explicit UTC instant;
- callers never write `unixepoch('now')` or `datetime('now')` themselves;
- one logical result, transaction, or query computes `now` once and derives
  explicit integer `start`/`end` values in Rust (using the existing period
  vocabulary and half-open intervals), binding them and formatting row values
  with `datetime(?N, 'unixepoch')` rather than recomputing current time in
  SQL;
- the shared helper owns the current-time query text; existing private
  synchronous helpers in `usage.rs` and `retention.rs` delegate to it or are
  removed in favor of it, and the existing async `Persistence::database_now`
  may delegate to the same query where applicable;
- apply this to the dashboard and operator window queries listed in section 2
  without changing their period vocabulary, limits, or figures. M015 applies
  the same helper to financial hold, settlement, and replay checks; M013 does
  not edit those financial predicates.

## 7. Ordered work packages

### Work package A — PostgreSQL URL, TLS, and shared validation (db)

Intent: an operator cannot configure TCP plaintext fallback, and the database
owner exposes one validation interface for startup and (in M016) `check-config`
to consume.

Required changes: the `db/postgres.rs` validation interface and the
`Database::open` call, plus focused unit/startup tests for TCP
`disable`/default/`prefer`, TCP TLS-required, Unix-socket `disable`, malformed
URL, and redacted errors.

Acceptance evidence: unit tests do not dial; `Database::open` refuses unsafe
configuration before pool creation; the interface is exported and returns
secret-free errors for M016's `check-config` consumer; `runtime.rs` is
unchanged by M013; `docs/deployment.md` states the enforced rule.

### Work package B — Migrate before coordination on every entry path (server)

Intent: all three server entry points fail closed before coordination or
serving effects when migration cannot complete.

Required changes: one shared startup sequence in `server/mod.rs`, with the
three named entry points consuming it; tests inject migration/checksum/
version-ahead failure and assert no coordination lease, no task start, and
no served listener (`run_with_digest` binds only after migration; the
caller-owned variants leave the supplied listener unused).

Acceptance evidence: all entry paths pass the ordering test; a deliberately
reordered call fails; existing startup and shutdown behavior remains.

### Work package C — Explicit PostgreSQL test gating and CI selection (tests/CI/tooling)

Intent: a missing PostgreSQL URL cannot masquerade as a passed PostgreSQL
suite, and a required CI run cannot skip the gates or run workers standalone.

Required changes: ignored annotations/helpers in the named test files, exact
subprocess-helper list, workflow `--ignored` invocations with URL set and
helper filters, and the gating tooling guard.

Acceptance evidence: default run reports explicit ignored tests; an explicit
`--ignored` run without the URL fails naming the variable; with a disposable
PostgreSQL URL the selected gates and workers run; the workflow guard fails
if any selector loses `--ignored`, the URL, or a helper filter.

### Work package D — Executable operation specs and PostgreSQL concurrency witnesses (db/tests)

Intent: the concurrency declaration is part of production execution, and every
locking class has a PostgreSQL race witness.

Required changes: checked transaction/spec consumption, locking-class
primitives or corrected catalog entries, and concurrency tests through the
checked entry for every class plus the existing financial cases.

Acceptance evidence: a metadata-only or mismatched spec is refused before
commit; a deliberately removed row lock/unique/optimistic guard fails its
witness; all PostgreSQL witnesses pass with independent sessions and bounded
synchronization; no transaction spans provider I/O.

### Work package E — One UTC bound in dashboard/operator queries (db/domains)

Intent: one result cannot straddle two database clock reads.

Required changes: shared `database_utc_now` helper, delegation of the private
synchronous helpers, explicit start/end bindings in the named dashboard and
operator statements, and static/functional regression tests.

Acceptance evidence: no affected domain statement contains a direct
`datetime('now')` or `unixepoch('now')`; a fixture at a window boundary is
included or excluded consistently; the helper query text exists once; no
period vocabulary or figure changes.

### Work package F — Documentation, registry, and closure (planning)

Intent: the control surface states the corrective and later closure records
the real PostgreSQL evidence.

Required changes: `docs/deployment.md` TLS/startup wording, affected
architecture paragraphs, roadmap/registry status, and future
`plans/closure/public-production/013-status.md`.

Acceptance evidence: docs match the implemented rules; plan status, roadmap
section 12, and registry agree; closure cites focused, serial, tooling, and
PostgreSQL runs with environment scope; no historical closure or migration
is rewritten.

## 8. Failure, cancellation, restart, contention semantics

- Validation failure refuses startup before a pool, dial, migration, lease,
  or listener. No SQLite fallback and no stale capacity state is used. Error
  paths remain secret-free and survive restart identically.
- Migration failure, checksum drift, or version-ahead refusal stops every
  entry point before coordination, background tasks, or serving. Where the
  entry point owns the bind (`run_with_digest`), the refusal also precedes
  the bind; the caller-owned listener variants drop the supplied listener
  unused. A restart retries the same fail-closed order; it never begins
  serving on a partially migrated schema.
- A PostgreSQL-gated test selected without the URL fails; it does not skip,
  return, or report success. The default suite reports the test as ignored.
  Subprocess workers remain parent-owned and are not selected standalone.
- A checked transaction with a missing, read-incompatible, or
  locking-incompatible spec rolls back before commit; no partial posting or
  state transition remains. Cancellation keeps the existing PostgreSQL
  rollback/cancellation ownership guard, and no transaction or row lock is
  held across provider, stream, or file I/O.
- A PostgreSQL concurrency witness synchronizes on observable row locks,
  unique constraints, or barrier state with a bounded timeout. Lease loss or
  lock refusal fails the operation; no fixed sleep or yield-count loop is
  accepted.
- A failed database-clock read aborts the query or transaction; there is no
  node-clock fallback. One explicit bound means a query cannot include a row
  from one clock value and exclude another row from a later value.
- No runtime task, lease, or state is added by this corrective beyond the
  existing startup and transaction paths.

## 9. Compatibility and migration

No schema change, migration, migration checksum, schema manifest version,
configuration leaf, public route, request/response field, or stored vocabulary
changes. The PostgreSQL URL remains under `[database].url_env`; only its
validation becomes fail-closed for TCP plaintext modes. A Unix-socket
`sslmode=disable` deployment remains valid. Existing PostgreSQL TLS mode
support and WebPKI roots remain the connector owner.

Existing SQLite and PostgreSQL queries keep their results and period semantics;
they now bind one database-clock instant instead of recomputing it. Existing
manual ignored tests keep their manual reasons. Existing CI command names may
change only to add `--ignored` and helper filters; the default suite's ignored
count becomes truthful and is recorded by M016.

## 10. Required tests

- `rust/src/db/postgres.rs` unit tests: TCP `sslmode=disable`, default, and
  `prefer` refused; TCP TLS-required accepted structurally; Unix-socket
  `sslmode=disable` accepted; malformed/unsupported input refused; error
  text contains no URL, user, password, or host.
- Validation-owner export test: `Database::open` calls the shared validator
  before TLS/pool creation; the interface is exported for M016's
  `check-config` call site and returns a typed secret-free error for unsafe
  TCP config; M013 leaves `runtime.rs` and its `EXIT_VALIDATION` tests to
  M016.
- Startup ordering tests for `run_with_digest`, `serve_listener`, and
  `serve_listener_with_inference`: migration/checksum/version-ahead failure
  leaves no coordination lease or background-task effect and no served
  listener (`run_with_digest` binds only after migration; the caller-owned
  variants drop the supplied listener unused); a successful path migrates
  before coordination.
- PostgreSQL gating tests: default ignored reporting; explicit `--ignored`
  run without the URL fails naming `EGGPOOL_TEST_POSTGRES_URL`; with a
  disposable URL the selected parent tests run and spawn workers; CI/workflow
  guard proves URL, `--ignored`, and helper filtering; no silent return
  remains.
- Contract tests: production checked transaction rejects missing/read/
  incompatible specs; each locking class has a PostgreSQL concurrency witness
  through that path; the nine existing financial race cases still pass;
  deliberate removal of a lock/unique/optimistic guard fails its witness; no
  fixed sleeps.
- UTC helper and window tests: helper returns one `UtcTimestamp` from the
  database clock; no affected dashboard/operator statement contains direct
  `datetime('now')`/`unixepoch('now')`; boundary fixture shows one
  consistent half-open window; private synchronous helper duplication is
  gone.
- Tooling: new PostgreSQL gating and UTC-query guards fail on deliberate
  regressions; existing persistence-boundary and plan guards pass unchanged
  (M016 owns the scanner rewrite and driver-import removal).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

With `EGGPOOL_TEST_POSTGRES_URL` set to a disposable PostgreSQL database,
run the PostgreSQL-gated targets with `--ignored --test-threads=1` and the
maintained exact helper-filter list, including `persistence_contract`,
`postgres_migrations`, `postgres_configuration`,
`schema_manifest_postgres`, `postgres_concurrency`, `multi_instance`,
`cluster_mode`, and the `coordination::postgres_tests` library filter. A
missing URL must make that invocation fail. Do not claim a hosted CI or
representative-hardware result from a local disposable database.

## 12. Documentation updates

- `docs/deployment.md` — TCP PostgreSQL TLS requirement, refused plaintext
  fallback, Unix-socket `sslmode=disable` exception, and migration-before-
  coordination startup ordering.
- `architecture/deep-dive-deployment.md` — startup ordering and fail-closed
  database prerequisite wording where the entry path is described.
- `architecture/deep-dive-database.md` — the contract-execution paragraph for
  enforced `OperationSpec` locking metadata and the shared synchronous UTC
  bound; M016 separately corrects the broader production `sql::Connection`
  versus typed-contract description and must preserve this change.
- `CHANGELOG.md` under `[Unreleased]` — one operator-visible entry for
  fail-closed PostgreSQL TLS and migration ordering; do not edit released
  sections or M001's changelog bullet owned by M016.
- `plans/subsystems/public-production-roadmap.md` and `plans/registry.md` —
  status/closure updates when the milestone closes; future closure record
  `plans/closure/public-production/013-status.md`.

## 13. Acceptance criteria

- A TCP PostgreSQL configuration cannot disable TLS or silently fall back to
  plaintext; only a Unix-socket host may use `sslmode=disable`; all errors
  are secret-free.
- `Database::open` calls the one `db/` validation interface before TLS and
  pool creation; the interface is exported with secret-free errors for M016's
  `check-config` call site, and M013 makes no `runtime.rs` edit.
- All three server entry points migrate before coordination, leases, or
  tasks; `run_with_digest` also migrates before its listener bind, and the
  caller-owned variants drop a supplied listener unused on failure. Injected
  migration failure leaves no such effect.
- No PostgreSQL-gated test silently returns without the URL; selected
  ignored runs fail explicitly when it is absent; CI runs with the URL,
  `--ignored`, and helper filters; default ignored counts are truthful.
- Production write/command execution consumes the catalog spec and refuses an
  unsatisfied locking class before commit; every locking class has a real
  PostgreSQL witness through that path; no lock/transaction spans I/O.
- Dashboard/operator window SQL computes one database UTC bound through the
  shared helper and binds explicit half-open bounds; no direct
  `datetime('now')` remains in the affected queries; M015's financial
  semantics are unchanged.
- Focused, serial workspace, strict Clippy, no-default check/clippy, tooling
  guards, and applicable PostgreSQL runs pass; no schema/migration changes;
  docs/roadmap/registry agree.

## 14. Stop conditions

Stop and report rather than improvise when: a TCP safe configuration needs a
new TLS provider, CA source, or a change to ADR-0042/0043; validation would
need to echo the URL or accept plaintext fallback; an entry path needs
coordination before migration; a PostgreSQL test cannot be made explicit
without suppressing a real failure or inventing a hosted-CI claim; a locking
class cannot be made executable without changing a command's atomicity or
adding a schema migration; the UTC helper would require changing financial
settlement or hold-expiry semantics owned by M015; or the work expands into
M014, M016, or M017.

## 15. Closure evidence required

The closure record must contain: the exact validation start/refusal cases and
redaction result; startup migration-failure evidence for all three entry
points; the default ignored report plus explicit `--ignored` PostgreSQL runs
with the URL and helper filters (and any missing-URL failure); contract
spec/locking-class witnesses on PostgreSQL; UTC helper/static window checks
and boundary result; focused, full serial, strict Clippy, no-default, tooling
and release-doc commands with pass/fail/ignored counts and environment
scope; documentation/roadmap/registry diffs; and a statement that no schema,
migration, public contract, or historical closure record changed.

## 16. Handoff notes

- M013 owns the one PostgreSQL validation interface and the one synchronous
  `database_utc_now` helper. M015 and M016 consume them; do not add a second
  validator or UTC query. M016, not M013, moves `runtime.rs::check_config`
  behind the validation owner and removes its driver parse.
- M015 must not be pre-empted here: leave `billing_ledger.rs`,
  `user_budget.rs`, `instance_budget.rs`, payment replay scopes, and active-
  hold expiry to that plan.
- M014 owns leader/finalization/personal-upstream work; M016 owns the
  boundary-guard rewrite, the `runtime.rs::check_config` call-site move,
  production contract documentation correction, M012 ignored-count evidence,
  and changelog correction; M017 remains blocked.
- PostgreSQL tests require `EGGPOOL_TEST_POSTGRES_URL` (or a scoped
  `EGGPOOL_TEST_POSTGRES_URL_*` for a worker). Use a disposable database
  and isolated schemas; do not claim hosted-CI execution.
- All Rust tests run serially with `--test-threads=1`; strict Clippy is
  `-D warnings`; no fixed sleeps or yield-count synchronization; no secret,
  prompt, body, or credential enters a plan, log, or closure record.
- The plan status, roadmap section 12, and registry move together; one commit
  carries one registry status change. Do not promote M009 or rewrite M004–M007
  historical closure records.
