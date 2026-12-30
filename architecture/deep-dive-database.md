# Deep Dive: Persistence and Repositories

Back to [Architecture](README.md). See also [overview.md §9](overview.md), [Runtime](deep-dive-runtime.md), and [Background](deep-dive-background.md).

`Database` has two backends behind one persistence architecture: SQLite for
local and on-prem deployments and PostgreSQL for single-node public
deployments (M006). Production domain repositories execute backend-neutral
SQL through closures on `rust/src/db/sql.rs::Connection` owned under
`rust/src/db/domains/`; only `rust/src/db/` owns drivers and dialect detail.
`db/contract/` separately defines the typed operation catalog/port and
reusable contract/testing surface.

The completed control/projection storage investigation, including the schema-54 ownership census (the schema current when the investigation ran) and the test-only transaction-shape result, is recorded in [Persistence M010](persistence-control-projection-investigation.md). It rejects a production split under the current history and bounded-outage contract; WAL/NORMAL remains the SQLite production configuration.

## Ownership

`rust/src/db/` owns persistence: `connection.rs` (the serialized SQLite `Database` gate, backend selection, caller-owned transactions, and PostgreSQL lease/cancellation ownership guards), `postgres.rs` (bounded PostgreSQL pool, pure-Rust TLS, and checked-out connection lease), `sql.rs` (backend-neutral SQL facade, `PgSession`, and the explicit PostgreSQL adapter), `migrations.rs` (checksum-validated SQLite runner and advisory-locked PostgreSQL baseline runner), `domains/` (typed repository and SQL owners for identity, session, registration, policy, account registry, reload, lifecycle, admission, budgets, plans, billing, coordinator, personal upstream, requests, catalog, models, ping, dashboard, usage, health, metrics, public statistics, read models, and retention), `types.rs` (shared persistence DTOs), `contract/` (the backend-neutral persistence contract, declaration checks, and SQLite adapter), `schema_manifest.rs` (the logical schema authority and live validator), `mod.rs` (facade), and feature-gated `qualification.rs` (dependency-free tooling-only in-memory collector — `std` + `serde` + `TransactionKind` only, no new Cargo deps — compiled only with non-default `qualification-db-diagnostics`). `db/` owns only the `backup_to` snapshot primitive; orchestration lives in `operations/backup.rs`, and crash repair lives in `runtime_lifecycle/recovery.rs` plus coordinator reconciliation (`coordinator/reconciliation.rs`). `Database::open` is pinned to `tokio-rusqlite 0.8.0` (`bundled`, `backup` features) over `rusqlite 0.40.2` / `libsqlite3-sys 0.38.2`. PostgreSQL uses `tokio-postgres =0.7.19` and `tokio-postgres-rustls =0.14.0` (ring provider with bundled webpki roots; no OpenSSL). `Database::open` never creates directories: server startup (`server::run_with_digest`) and CLI maintenance opens (`runtime::open_maintenance_database` when the database may be created) ensure the database parent first via `operations::paths::ensure_parent_dir`, which creates missing parents and never modifies existing directories (installers own ownership and mode).

## Shared persistence contract and schema authority (public-production M002)

ADR-0042 is accepted. Production domain repositories execute backend-neutral
SQL through closures on `rust/src/db/sql.rs::Connection` owned under
`rust/src/db/domains/`; the SQLite and PostgreSQL adapters own driver access
and dialect details. `rust/src/db/contract/` separately owns the typed
persistence port and declarations: `error.rs` owns the neutral error taxonomy
(`closed`, `read-only`, `not found`, `conflict`, `constraint`, `busy`,
`migration`, `unavailable`, `integrity`, and backend cause), `capabilities.rs`
declares SQLite maintenance, shared coordination, and the database clock,
`clock.rs` makes UTC instants and half-open windows explicit, and
`operation.rs` defines typed operations and their `OperationSpec`
concurrency requirements. `sqlite.rs` implements the typed contract over the
existing `Database` and `AccountRepository` (now in
`rust/src/db/domains/accounts.rs` and re-exported through `db`); it adds no
second connection, pool, transaction path, or schema. The typed contract,
SQLite adapter, and reusable suite do not replace the production SQL-closure
execution path. `OperationSpec` declarations are collected in the domain
operation catalog; M013's checked `sql_snapshot` and `sql_transaction` entry
points validate the declaration and execution trace for calls routed through
them, but do not wrap every closure owned by `db/domains/`. Existing
`Database` callers remain compatibility wrappers during the M003-M005 port,
and no domain SQL or driver import may enter outside `rust/src/db/`.
`tests/tooling/test_persistence_boundary.py` keeps `ALLOWED_UNPORTED` empty
and detects SQL composition and driver use outside `rust/src/db/`, including
the raw, multiline, concatenated/formatted, and driver-reference cases in its
self-tests.

`rust/assets/db/schema_manifest.json` is the one logical schema authority for
schema v91: every table, column, logical type, nullability, primary key,
unique constraint, explicit index, CHECK expression, foreign key, and
observable trigger effect, tagged with its backend scope (`shared` for all
tables, `sqlite` for the SQLite trigger mechanisms, or `postgresql` for
backend-only objects). The SQLite validator in `rust/src/db/schema_manifest.rs`
introspects the live schema through `PRAGMA`/sqlite_master and fails closed on
table, column, logical-type, nullability, key, unique, check, index,
foreign-key, or trigger-effect drift; `validate_live_schema` checks the
91-entry migration checksum authority and requires manifest head 91. The same
module contains a PostgreSQL live-schema comparison against this logical
manifest, normalizing shared index direction, foreign-key actions, CHECK
expressions, seed rows, and SQLite-authored trigger effects promoted to the
shared PostgreSQL mechanism. PostgreSQL migration numbering is separate from
the logical schema version: the frozen v87 baseline is followed by the
PostgreSQL-only v88 coordination migration, paired v89 security-event CHECK
migration, M015's v90 `090_payment_replay_account_scope.sql`, M003's v91
`091_capacity_policy.sql`, and M035's v92 `092_billing_diagnostic.sql`; the
logical schema head is v91. Trigger effects remain structured
behavioral expectations (for example, a conditional revision increment or a
cache add) plus the dialect-owned mechanism, never copied trigger SQL. The
manifest carries no secrets or runtime data.

Logical type mapping is backend-neutral: SQLite `INTEGER` maps to signed
64-bit `integer` unless an explicit `col IN (0,1)` CHECK maps it to
`boolean`; `REAL` maps to `real`; `TEXT` maps to `text`, with a
`*_json` name mapping to `json` parsed in Rust; `TIMESTAMP` maps to UTC
`timestamp` (`TEXT` UTC instants included); and `BLOB` maps to `blob`.
The PostgreSQL adapter maps these to `BIGINT`/`INTEGER`, `DOUBLE PRECISION`,
`TEXT`, `BYTEA`, `BOOLEAN`, `TIMESTAMPTZ`, and `JSONB` or JSON text with the
same Rust-side parsing. M002 shipped SQLite only; M006 adds the PostgreSQL
backend.

`OperationSpec` records each declared operation's kind and concurrency
requirements, including locking and constraint requirements for atomic
commands. M013's checked `sql_snapshot` and `sql_transaction` entry points resolve
declarations against the domain catalog and validate execution traces for
calls routed through them. On checked command calls (`sql_transaction_by_name`),
the declared locking/constraint class is consumed and must have an execution-
trace witness before commit; a missing witness aborts the transaction. This
enforcement is scoped to checked calls: production domain SQL still runs
through `sql::Connection` closures, and not every closure is a typed contract
operation. Where a command requires check-then-mutate atomicity, its property
comes from the transaction and database lock or constraint described by the
operation declaration; this is not a blanket guarantee for every domain
closure. SQLite's single serialized gate
is not proof for PostgreSQL: M006 runs the reusable contract suite over
independent concurrent sessions through `rust/tests/persistence_contract.rs`
(generic over a `ContractFixture`, with a PostgreSQL case worker in
`postgres_contract_suite_runs_every_case`). The suite covers logical values,
null versus empty string, booleans, UTC boundaries, integer bounds, text/blob
fidelity, unique/check/foreign-key constraints, generated ids, commit/rollback,
idempotent conflict, trigger effects, and typed account operations, and
includes a deliberately broken fixture that must fail. M005 also validates
each domain's exact `ALL`/prefix/spec catalog and exercises empty projections,
catalog merge/preserve, durable health hydration and fail-closed behavior,
oldest-first bounded retention, and typed refusal of SQLite-only maintenance
by a PostgreSQL capability set.

The synchronous `database_utc_now(&mut sql::Connection)` helper reads one UTC
instant from the database clock. Each time-bound query or transaction captures
one bound and reuses it for its expiry/window predicates; a clock-read failure
aborts the operation instead of falling back to node time. Dashboard/operator
windows and billing settlement/active-hold checks use this shared helper.

Schema evolution under ADR-0042 updates this manifest and adds an append-only
SQLite migration plus its paired PostgreSQL migration. The PostgreSQL v87
baseline is frozen history, generated from the frozen v87 CHECK expressions and
never hand-edited: update the manifest, run
`uv run python scripts/generate_postgres_schema.py --write` (which also
rewrites `rust/assets/db/postgres/checksums.json`), and never change a
SQLite v1-v91 migration or either checksum ledger. The generated baseline is
`rust/assets/db/postgres/087_postgres_baseline.sql`; later shared changes are incremental migrations derived from the same
manifest, including PostgreSQL `089_security_event_payment_codes.sql`,
`090_payment_replay_account_scope.sql`, `091_capacity_policy.sql`, and
`092_billing_diagnostic.sql`. PostgreSQL `090` pairs with SQLite
`0089_payment_replay_account_scope.sql`, PostgreSQL `091` pairs with SQLite
`0090_capacity_policy.sql`, and PostgreSQL `092` pairs with SQLite
`0091_billing_diagnostic.sql`; the logical schema head is v91, not v92.

## Domain persistence port (public-production M003)

M003 moves the identity, session, registration, model/routing policy,
security-event, operator, account-registry, reload, and runtime-lifecycle
persistence slices behind typed modules under `rust/src/db/domains/`:
`identity.rs`, `session.rs`, `registration.rs`, `model_policy.rs`,
`routing_policy.rs`, `security_events.rs`, `operator.rs`, `accounts.rs`,
`reload.rs`, `lifecycle.rs`, and `admission.rs`. Each owns its SQL, row
mapping, and typed command outcomes; the calling domain module keeps
validation, authorization, token hashing and digest comparison, CSRF checks,
in-memory throttles, error mapping, and cache/snapshot decisions. The owned
domain modules (`identity.rs`, `web_session.rs`, `registration.rs`,
`model_policy.rs`, `routing_policy.rs`, `security_events.rs`,
`accounts/registry.rs`, `operations/operator.rs`, `runtime_lifecycle/recovery.rs`,
`reload.rs`), `server/middleware.rs`, and `server/mod.rs` contain no raw
SQL or rusqlite types. `AccountRepository` lives in
`db/domains/accounts.rs`; `RequestRepository` lives in `db/domains/request.rs`;
both are re-exported through the `db` facade. M004 moves the fused
credential/admission composer to `db/domains/admission.rs` and funding-facts
SQL to `db/domains/funding_source.rs`; `request/admission_facts.rs` applies
those owner-supplied facts to the policy caches. M005 moves the remaining
catalog, model, ping, dashboard, usage, health, metrics, public-statistics,
public-read-model, and retention persistence behind their typed owners under
`db/domains/`; shared DTOs are in `db/types.rs` and re-exported by `db/mod.rs`.

Domain operations publish their execution metadata through
`*_operation_spec` functions (`OperationKind`, `SnapshotRead`, or
`AtomicCommand { locking, constraints }`) and expose `ALL` lists; the domain
catalog collects these declarations. M013's checked SQL snapshot/transaction
entry points verify catalog agreement and execution traces for calls routed
through them. The reusable suite in `rust/tests/persistence_contract.rs`
checks every declared spec and exercises single-use token consumption,
session revocation and rotation, unique identity constraints, policy
revisions, audit atomicity, and lifecycle updates against the SQLite adapter.
`tests/tooling/test_persistence_boundary.py` keeps `ALLOWED_UNPORTED` empty;
its M003/M004/M005 module lists are regression sentinels that fail if SQL or
a driver import is reintroduced in a ported module.
No schema, migration, config leaf, route, dependency, or runtime/ceiling
behavior changed.

## Domain persistence port (public-production M004)

M004 moves the money, budget, plan, billing, coordinator, personal-upstream,
admission, and request persistence slices into typed owners under
`rust/src/db/domains/`: `user_budget.rs`, `instance_budget.rs`,
`commercial_plan.rs`, `funding_source.rs`, `billing_{ledger,tariff,payments,delivery}.rs`,
`coordinator_{publication,finalization,reconciliation,endpoints}.rs`,
`personal_upstream.rs`, and `request.rs`; `admission.rs` and
`routing_policy.rs` are extended. M005 subsequently moves the catalog, model, ping, dashboard, and usage slices
into `db/domains/{catalog,models,ping,dashboard,usage}.rs`, with additional
health, metrics, public-statistics, public-read-model, and retention owners;
shared DTOs move to `db/types.rs` and remain available through the `db` facade.
`RequestRepository` is re-exported from its domain owner through that facade. SQL and
driver access for these slices stays only under `rust/src/db/`. Callers keep
validation, authorization, error mapping, tariff/settlement/budget math,
policy, and sequencing. Each `OperationSpec` describes the declared read or atomic-command class
and its concurrency requirements/constraints. M013's checked transaction
path validates declarations and execution evidence only for calls routed
through its checked entry points; it does not make every domain SQL closure a
typed command. Coordinator publication/finalization use one SQLite gate
transaction in their `coordinator_*` owners, with no provider, stream, or file
I/O held across the transaction.

The M005 repository port keeps `ALLOWED_UNPORTED = {}`. The boundary test's
`PORTED_M005_MODULES` list protects application callers, while the SQL and
driver scanner remains empty outside `rust/src/db/`; no public API, schema,
migration, route, dependency, configuration, or persistence behavior changes
in this repository split.

## PostgreSQL concurrency checklist (public-production M006)

- **Ledger posting and balance:** lock the account/bucket balance row or use
  an atomic conditional balance update, and enforce the unique posting source
  key; prepaid balances cannot cross zero.
- **Credit grant and replay:** enforce a unique idempotency/rail key; same-amount
  replay is a no-op, while a changed amount conflicts before any posting,
  period, audit, or balance mutation.
- **Plan period opening:** enforce one unique open period per account.
- **Budget holds:** lock the relevant rows, enforce unique reservation identity,
  and condition settlement on `active → settled` so concurrent admission or
  release cannot over-reserve or over-release.
- **Plan assign/unassign/remove:** lock the affected rows, check the assignment
  version, and write its audit record atomically.
- **Publication:** one transaction with row locks, unique request/attempt/
  reservation keys, a conditional pending-state update, and no provider,
  stream, or file I/O held across it.
- **Finalization:** one transaction with row locks, a conditional terminal
  update, unique settlement keys, and replay as a no-op.
- **Reconciliation:** bounded conditional updates that re-guard the current
  state before each repair.
- **Personal-upstream grants/bindings:** enforce unique grant and binding keys
  and conditional withdrawal. Config/env file mutation remains node-local
  until public-production M007.
- **Request completion:** condition completion on the row still being pending.

### Financial write-path lock discipline (public-production M037)

Financial writes share one account-row lock acquisition per top-level
transaction through `billing_ledger::lock_account_guard`: it selects the
`users` row with `FOR UPDATE` on PostgreSQL (a plain select under SQLite's
serialized gate), records existence, and returns a transaction-scoped,
non-`Send` guard. Guarded settings, bucket-cache, and posting helpers lock each
dependent row at most once per transaction, invalidate cached reads after a
write, and keep the canonical order account → settings/cache → period/split/
posting. `expire_due_periods` resolves its bounded due set and then locks each
distinct account in sorted order once; an empty due set completes as a checked
no-op with an always-empty row-lock read so `billing_ledger.expire_due_periods`
still satisfies its declared `RowLock` trace on PostgreSQL. Every financial
command remains one strict `sql_transaction_by_name` command with unchanged
isolation, constraints, replay keys, floor checks, and error mapping; no SQL
moves into handlers and no schema, configuration, or isolation changed.
`db/domains/billing_write_path_tests.rs` pins one account lock per top-level
command and the guarded-helper source rule; `postgres_concurrency`'s
`guarded financial write-path transactions` case covers held-lock
different-account progress and same-account serialization, concurrent credits,
sorted expiry without deadlock, concurrent settlements, consent/settings
serialization, and one auto-top-up disable across concurrent delivery passes.

SQLite tests serialize writers behind the single gate and therefore cannot
prove cross-session concurrency. M006 runs these operations with concurrent
PostgreSQL sessions across independent pooled connections in
`rust/tests/postgres_concurrency.rs`: each case owns a disposable schema,
runs in a subprocess worker, and observes contention through row locks,
unique constraints, barriers, and bounded timeouts rather than fixed sleeps.
Deployment-capacity M009's paired, declared-public comparison ran on a
virtualised Linux guest and closed with a no-go: it supports no runtime or
transport-ceiling change and is not a representative serving-envelope claim.
The separate public-production M008 physical paced-stream condition is observed
through M020 on representative Linux hardware, and representative-host M009 ran
the 51-cell SQLite, PostgreSQL-single, and PostgreSQL-multi matrix against
PostgreSQL 16.16. The first matrix exposed the M023 coordination defect (a
serializable snapshot fixed before an advisory-lock wait); the corrected
binary's rerun results, raw error rates, and binding limits are recorded in the
[M009 evidence index](../artifacts/qualification/public-production-m009/README.md);
no capacity guarantee is inferred from them.

### Capacity-audit persistence coverage (public-production M038)

The non-shipping `--capacity-audit` mode drives the shipped persistence
contract and never adds a qualification-only backend, schema, or SQL path
(ADR-0042). Functional runs use the local SQLite single-node database; a
representative run uses the disposable PostgreSQL multi-node database derived
from the operator-supplied URL and the shipped two-node fenced coordination
path (ADR-0043). Each scenario observes state only through the existing
domain repositories and bounded read-only audit queries, and records
machine-readable correctness audits for ledger postings, balance-cache
reconciliation, settlements, credits, plan periods, pending requests, active
reservations, capacity permits, task-leader fencing, shared limits, access
control, PostgreSQL outage fail-closure, and lease fencing. A failed audit
forces the scenario `fail` and withholds its capacity fact.

The financial-concurrency scenario exercises payment replay and conflict
classification by reference, concurrent consent/settings and top-up request
creation, plan-period expiry under sorted per-account row locks, guarded
ledger and settlement commits, and ledger/balance-cache reconciliation. The
admission and auth scenarios observe node/leader lease epochs, expired lease
rows, scoped throttle rows, capacity permits, and settlement/top-up delivery
state through bounded allowlisted queries. The runner records only counts,
bounded categories, and database-time-derived facts; DSNs, credentials,
accounts, and raw rows never enter a report. Database pool/lock waits and
other surfaces the scenario does not measure are recorded as explicit
`unmeasured_surfaces` (null facts are never zero), and no report is written
when sanitization, validation, child cleanup, or a correctness gate fails.
Representative execution remains an operator step and M038 stays blocked until
then; no schema, migration, configuration, or persistence boundary changes in
this milestone.

## PostgreSQL backend (public-production M006)

`postgres` is a default-on Cargo feature. Building without default features
keeps the direct/non-SSH proxy paths and makes `[database].backend =
"postgres"` fail closed with a typed unsupported-capability error; it never
falls back to SQLite and never creates a local SQLite file. `[database].backend`
is `"sqlite"` (default) or `"postgres"`, and every `[database]` leaf is
restart-required; reload never switches backends.

The adapter in `rust/src/db/sql.rs` is a narrow PostgreSQL adapter, not a SQL
transpiler: it converts `?N` placeholders to `$N` with a scanner that skips
quoted literals, quoted identifiers, and comments, qualifies
`public.json_object` so PostgreSQL 17 resolves the compatibility function,
maps neutral values to driver parameters, and decodes PostgreSQL type OIDs
with typed errors. Domain modules still issue one backend-neutral SQL text
per operation; dialect differences are explicit and adapter-owned. Portable
SQL uses `strftime('%Y-%m-%d', ...)` for daily buckets (PostgreSQL resolves
the baseline's `public.strftime`), integer epoch math where supported, and
shared forms such as `COALESCE`, `IS NOT DISTINCT FROM`, and
`INSERT ... ON CONFLICT`; the generated baseline supplies the SQLite-shaped
compatibility functions (`public.datetime`, `public.date`, `public.strftime`,
`public.unixepoch`, `public.julianday`, `public.ifnull`,
`public.eggpool_lastval`, and the JSON helpers). Shared SQL also avoids
backend-rejected expression shapes: boolean aggregates use
`SUM(CASE WHEN ... THEN 1 ELSE 0 END)`, and nullable filter parameters carry
explicit type context (`CAST(?N AS TEXT)`) so PostgreSQL can infer the bound
type. `tests/tooling/test_postgres_sql_portability.py` guards both classes
across `rust/src/db/**/*.rs` with no exception allowlist, and
`rust/tests/postgres_read_compatibility.rs` executes the affected read paths
against SQLite and PostgreSQL.

The pool in `rust/src/db/postgres.rs` is fail-closed: `Database::open`
establishes the first connection before returning, never creates a local
file, and maps a missing, empty, or unparseable `url_env` variable, a
saturated pool, or a connect/acquire timeout to typed configuration/busy
errors that name the operation and environment variable but never the URL or
user information. `pool_max_connections` bounds the pool to 1-64 (default 8).
One mutex-protected pool state owns the idle list, checked-out reservation
count, and closed flag; a lease returns a healthy client to the idle list only
after that state is updated, and a closed client or a pool close discards it.
The bounded `database_pool` projection on `/api/stats/runtime` reports
capacity, in-use and idle connections, acquire count, and wait
count/total/maximum in milliseconds from one coherent state snapshot, so
`idle + in_use <= capacity` holds at every observation; SQLite and builds
without the `postgres` feature report `null`. The counters are process-local
observations and never influence acquisition or admission.

Each idle slot owns a bounded 256-entry prepared-statement cache. `PgSession`
clones the slot's `Arc` cache, reuses a cached statement only on that physical
connection, and drops the cache when the slot is discarded, closed, or fails;
`prepare` still records its trace action on every call, including cache hits.
Identity lookup is lazy: a successful INSERT sets a pending flag and
`Connection::last_insert_rowid()` runs `SELECT eggpool_lastval()` through the
cached path only when a caller reads the id. SQLSTATE `55000` or NULL keeps the
previous identity (zero on a fresh physical connection); other database errors
propagate as `DatabaseError::Query`. SQLite keeps its eager behavior.

PostgreSQL busy failure — `DatabaseError::BackendBusy` from the five-second
acquire timeout, the session five-second lock timeout (`55P03`), query
cancellation (`57014`), or the driver busy/serialization classification —
maps in the direct publication and finite/stream finalization paths to
`EndpointError::BackendBusy`: HTTP `503` with `Retry-After: 5` and the stable
`service_busy` client code. SQLite `DatabaseError::Busy`, generic database
errors, injected faults, and `PublicationError::Compensation` stay
non-overload (500/internal or claim) and never gain a retry hint. Pool sizing,
the acquire timeout, and every transport/runtime ceiling are unchanged. See
[deployment.md](../docs/deployment.md) for the operator scaling and overload
boundaries.

### Lease, cancellation, and transaction ownership

Every blocking PostgreSQL path moves the `PostgresLease` into its
`spawn_blocking` closure, so dropping the async future cannot return the
connection (or release its pool permit) while the query or transaction command
is still running. One-shot `sql_with_named_transaction` and
`begin_transaction_after_begin` arm a drop guard that marks a cancelled
future; the closure checks the flag before `COMMIT`, rolls back instead, and
returns the lease only after the rollback. A transaction guard owns the lease
and rolls back on error or unwind; a failed `ROLLBACK` marks the lease
discarded so the connection never returns to the pool.

`DatabaseTransaction` shares one `PostgresTransaction` lease slot, an async
operation gate, and an atomic phase (`Open`, `Committing`, `Committed`,
`RollingBack`, `RolledBack`). `call`, `commit`, and `rollback` serialize on the
gate and move the lease into their blocking closure; `call` returns the lease
to the slot before the gate releases, so an in-flight statement can never
strand the connection. `commit` and `rollback` claim the phase and mark the
holder finished before awaiting, so `Drop` cannot issue a competing
`ROLLBACK`. Dropping an open transaction transitions `Open -> RollingBack` and
schedules a rollback task that waits for the gate, takes the lease, rolls
back, and only then returns it. PostgreSQL maintenance commands
(`quick_check`, `vacuum`, `checkpoint`, `checkpoint_maintenance`, and
SQLite backup/restore) return the typed `sqlite maintenance` refusal.

The migration runner takes a fixed session-level advisory lock on one leased
connection, validates the embedded PostgreSQL checksums first, re-reads
`_migrations` after the lock, and applies each pending PostgreSQL migration
in its own transaction with its ledger row. It temporarily sets
`lock_timeout = 0` for that fixed migration lock so concurrent startup
migrations keep unbounded cross-process waiting, then restores `'5000ms'`
before returning the lease; a failed restore discards the lease. It holds the
lease and advisory lock in the blocking closure, checks cancellation between
migrations, and rolls back the in-flight migration before releasing the lock;
a failed unlock or rollback discards the lease. SQLite keeps its single atomic
transaction across all pending migrations.

CI runs these PostgreSQL targets in a dedicated `postgres` job with a
`postgres:17` service: `persistence_contract`, `postgres_read_compatibility`,
`postgres_migrations`, `postgres_configuration`, `schema_manifest_postgres`,
`postgres_concurrency`, and `multi_instance`. Tests run serially; the
concurrency and read-compatibility parents fail in CI when
`EGGPOOL_TEST_POSTGRES_URL` is unset and skip locally.

## Multi-instance coordination (M007)

M007 added no SQLite migration and left SQLite at the then-current v87
schema. PostgreSQL adds migration v88
(`rust/assets/db/postgres/088_coordination_tables.sql`) for shared
coordination buckets, capacity permits, flush-event identities, node/leader
leases, raw-body reservations, throttles, and visibility revisions. The later
shared schema change adds SQLite migration 88 and its paired PostgreSQL
migration v89 (`rust/assets/db/postgres/089_security_event_payment_codes.sql`)
to widen the shared `security_events` event-code and principal-kind CHECK
vocabularies for the operator payment boundary.

M003 adds SQLite migration 90 (`0090_capacity_policy.sql`) and paired
PostgreSQL `091_capacity_policy.sql` for the `capacity_policy` overrides.
Those rows remain the source of the closed cap vocabulary and limits. Multi
mode uses the existing v88 `coordination_capacity_permits` and
`coordination_leases` tables for shared enforcement; single mode and SQLite
keep the process-owned `CapacityRegistry` and run no shared capacity SQL.

`rust/src/coordination/mod.rs::SharedCoordination` is the one PostgreSQL
implementation of the coordination ports. It uses PostgreSQL database time,
short `SERIALIZABLE` transactions, and advisory locks for shared updates.
`rust/src/db/domains/coordination.rs` centralizes each operation's lock keys
and passes them to `Database::sql_coordination_transaction_by_name`;
`rust/src/db/connection.rs` normalizes the keys (sorted, deduplicated, with
exclusive dominating shared) and, on PostgreSQL, acquires each entry as a
session-level `pg_advisory_lock` or `pg_advisory_lock_shared` before `BEGIN`, so
the transaction takes its snapshot after any lock wait (M023). Every pooled
session carries `lock_timeout = '5000ms'`, so an advisory or row lock wait
fails closed with SQLSTATE `55P03` instead of parking the connection
indefinitely; query cancellation (`57014`) classifies the same way. Both map
to `sql::Error::Busy` and `DatabaseError::BackendBusy`, and the blocking
closure returns its pool slot once the server ends the wait. Every non-node
key stays exclusive; only the node key is shared for hot operations while
`renew_node_lease` takes it exclusively. The in-transaction
`pg_advisory_xact_lock` calls stay as reentrant defense for non-node keys, and
hot operations take no exclusive in-transaction node lock. The transaction
guard releases session locks in reverse order after commit or rollback and on
drop; cancellation before, during, or after acquisition returns without commit,
with a wait already blocked on the server bounded by the same five-second
timeout; a partial-acquire or unlock failure discards the pooled lease so a
lock-bearing connection cannot reach another caller. Bounded serialization
replay keeps holding the same session lock set.

Shared admission fairness and raw-body reservations use namespace-scoped hashed
advisory keys instead of one global lock per operation (M032). The coordinator
helper derives `eggpool:{namespace}:{hash}` from an explicit namespace and
hashed subject key (fairness global/principal, raw-body principal), builds
sorted/deduplicated session lock sets with exclusive dominating shared, and
uses `eggpool:{namespace}:namespace-gate` only when creating a new tracked
principal requires the exact live-count check. Fairness pre-locks only the
configured global key and the requesting principal key; existing-principal
consumption never takes the namespace gate. A first-time principal uses a
two-pass outer retry: the first serializable attempt returns without writing
when the bucket is absent, and the retry pre-locks the namespace gate before
`BEGIN`, so the live count, expiry, insert, or existing
`principal_state_capacity` refusal is decided under the gate with database
time. Raw-body reserve and grow lock only the hashed principal key (grow reads
the reservation's immutable principal first, then re-verifies lease, expiry,
principal relationship, and other reservations), while a new active principal
uses the same two-pass raw-body gate for its exact `max_tracked_principals`
check. The exact global fairness bucket remains one deliberate serialization
point when configured; an unconfigured global limit takes no global key.
Node-lease fencing, fail-closed busy/lease-loss mapping, cancellation cleanup,
reverse unlock, and residual-lock discipline are unchanged.

Shared authentication throttles use the same namespace-scoped hashed
advisory-key pattern without changing the v88 `coordination_throttles`
schema (M036). Login checks and failure recording lock the hashed account and
IP keys together in sorted/deduplicated order plus the shared node key;
registration, personal-token, and clear operations lock only their hashed
subject key (login-account, registration, personal-token) plus the node key.
A missing or expired key that needs the exact live bucket count or oldest-row
eviction uses a two-pass outer retry: the first serializable attempt returns
without writing, and the retry pre-locks the narrow login-bucket gate (shared
by login account, IP, and personal-token bucket capacity) or the
registration-bucket gate before `BEGIN`, then rechecks count/expiry with
database time and performs the insert or eviction under that gate. Existing
active keys update without taking the namespace gate.
`clear_login_failures` deletes only the matching login-account row under the
account key and a live-lease check. Same-account operations (across IPs),
same-IP operations (across accounts), same-registration-key,
same-token-key, and new-key gate operations remain serialized as documented;
unrelated keys proceed concurrently. Lock names contain namespace + hash and
never raw usernames, addresses, or tokens; lease-loss, busy, and cancellation
failures fail closed and leave no residual advisory locks.

The global-task leader lease (`lease_kind = 'leader'`) uses one code-owned
60-second database-time TTL and a derived TTL/3 (20-second) renewal cadence
from `rust/src/coordination/mod.rs`; acquisition, renewal, verification, and
release keep holder-id, fencing-epoch, and `expires_at > now` predicates. A
follower cannot acquire before database-time expiry, an expired or replaced
holder cannot renew, delete the new holder's row, or commit a leader-fenced
write, and exactly one contender acquires the next epoch. The task supervisor
renews concurrently during an active callback and aborts it with
`LeaderUnavailable` on renewal failure; renewal is aborted and awaited on every
callback exit. No schema, migration, configuration leaf, or lock-order change
accompanies the shorter TTL, and failover is bounded only while database time
and scheduler execution are healthy.

The node lease has a 30-second database-time TTL and a ten-second renewal due
cadence. `renew_node_lease` is the sole writer of the node lease row: under the
exclusive node lock it extends the lease or, after another node took ownership,
bumps the fencing epoch and deletes stale capacity and raw-body rows for the old
epoch. Hot coordination operations take the shared node lock and verify holder,
epoch, and expiry with a read-only query, so they never update the lease row. A
node whose renewal has not run within the TTL fails closed with the lease-lost
classification instead of letting a request extend the lease;
`consume_token_rate` is the documented point-in-time exception inside the READ
COMMITTED publication transaction (no session locks, read-only lease check; a
racing expiry can still allow one soft bucket charge). Active reads filter
`expires_at > now` and live-lease joins so expired rows never count; per-request
broad expiry DELETEs are gone, and the 60-second bounded `prune_expired` pass
(256-row batches per table, capacity removal count preserved) is the sole
reclaimer. Capacity acquire, renewal, release, and cleanup use typed operations
in `rust/src/db/domains/coordination.rs`; SQL stays behind the `db/` boundary.
Active capacity usage joins the v88 permit row to the current unexpired node
lease with the matching fencing epoch, and a multi-key acquire inserts all
permits or none. The process selects shared coordination only in
`cluster.mode = "multi"`; single mode keeps process-local implementations.
This layer does not become a second policy core: authorization and
monetary/billing state remain in their ordinary transactional domain
operations and are never leased or cached.

## Connection and gate

SQLite's `Database` holds one async connection behind one semaphore permit
(`gate`) plus one worker. `DatabaseConfig::default` is SQLite WAL with
`synchronous = "NORMAL"`; `configure` enforces `foreign_keys = ON`, the busy
timeout, WAL mode (verified on file databases), synchronous level, and the
optional journal-size limit. `call` runs one fenced closure; `with_transaction`
runs `BEGIN IMMEDIATE` / body / `COMMIT`-or-`ROLLBACK` as one unit;
`begin_transaction` returns a caller-owned `DatabaseTransaction` (`call`,
`commit`, `rollback`) whose gate permit is held until finished — the primitive
behind the reload acceptance window. Ordinary repository writes use
`with_transaction`, never the long-lived handle. PostgreSQL reuses the same
`Database` facade and `DatabaseTransaction` surface over a bounded pool of
checked-out leases, with the per-operation gate and phase described above.

A managed inference request acquires one boundary (the SQLite gate or one
PostgreSQL lease) before publication: one
`ReadKind::CredentialAdmission` acquisition composes the access state and,
when permitted, the personal credential read from
`db/domains/identity.rs` with the admission-facts read assembled by
`db/domains/admission.rs`. That composer reads policy revisions through their
own persistence owners and accounting funding facts through
`db/domains/funding_source.rs`; `request/admission_facts.rs` applies those
raw facts to owner-held policy caches. Each owner keeps its own statement,
and the composer only sequences owner-supplied connection-level reads inside
one acquisition, so no module holds a second copy of another module's SQL.
The authentication middleware pins the generation lease and carries the
request-local facts seed into `admit_inference_body`; a generation mismatch
or an unavailable lease falls back to re-reading facts under the body path's
own lease. Browser-session authentication is one read-only
`ReadKind::Session` acquisition, and `last_used_at` is refreshed in a separate
acquisition only when the 15-minute refresh is due. `DatabaseReadCounts` and
`QualificationDbSnapshot` count the combined acquisition once under its own
kind (`credential_admission_reads`) and the session read separately
(`session_reads`) rather than double-counting the agreement kinds. The
revision probes stay per request, because an operator command can commit a
revision while the instance is serving, and no fact is cached across
requests: every value is dropped with the request that read it.

## Failure and integrity contract

Commit/rollback ambiguity fails closed: on SQLite body failure maps to
`Transaction`/`Sqlite`, rollback failure to `RollbackFailed` (marks closed,
closes the connection), commit failure to `CommitFailed` (closes only when the
safety rollback also failed). On PostgreSQL body and command failures map
through the neutral SQL taxonomy to `Query`/`BackendBusy`/`Unavailable`;
`55P03` lock timeouts and `57014` query cancellations join the busy class while
the migration advisory-lock wait is the one unbounded exception; a
failed commit attempts `ROLLBACK`, and a failed rollback or failed session
advisory unlock marks the lease discarded so the connection cannot return to the
idle list. `BackendBusy` is the only PostgreSQL database variant that crosses
the endpoint boundary as the `503` overload response with `Retry-After: 5`; a
generic `Query` or `Unavailable` failure remains a 500/internal or
finalization error. `MigrationChecksumMismatch`, `UnknownMigration`, `MigrationNameMismatch`, and `ReadOnlyMigration` refuse startup before use. `quick_check` (`PRAGMA quick_check = ok`), `vacuum`, `checkpoint` (passive), `checkpoint_maintenance` (opportunistic, below), and `cleanup_retention` (a row target per tick under `RetentionCleanupPolicy`: the tick retires eligible rows until it reaches the target, the eligible set is empty, or the time budget elapses, and it never selects a pending request, a request that still holds an active reservation, or a consumed registration row - that row is the durable address-to-member link recovery follows; the request selection is ordered by `started_at` so it rides `idx_requests_started`, and `oldest_retained_request_at` is an indexed `LIMIT 1` lookup rather than a count; a tick also retires `model_info_observations` older than the configured `[model_info].known_ttl_s` seconds and `web_sessions` rows that can no longer authenticate - revoked, expired, or idle beyond the shared twelve-hour window - with each new deletion selection index-backed by migration 87) complete the SQLite surface. `quick_check`, `vacuum`, `checkpoint`, and `checkpoint_maintenance` return `UnsupportedCapability { capability: "sqlite maintenance" }` under PostgreSQL, and SQLite-only backup/restore maintenance is refused the same way. Repositories never store credentials, prompts, raw bodies, or cache keys, and accept no unbounded diagnostic content. Compatibility fixtures under `tests/fixtures/` are test-only.

## Migrations

Migrations are embedded from `rust/assets/db/migrations/` (zero-padded `0001_*.sql`…`0091_*.sql` = versions 1–91) with `checksums.json` (`files` map, 91 entries), validated by `MigrationRunner::validate_embedded_checksums` before any database use. Migration 55 adds downstream identity and credential storage without repurposing upstream `accounts`; migration 56 adds browser sessions and CSRF digests; migration 57 adds user/auth-epoch attribution to request rows and selector-parent linkage; migration 58 adds local model-policy profiles, exact rules, per-user overrides, instance denials, and a monotonic policy revision; migration 59 adds user budget rules, request holds, attempt usage, audit, and bounded user/model/time rollups; migration 60 adds bounded secret-free administrative audit events; migration 61 adds the hard/estimated enforcement mode, worst-case hold facts, and price provenance to the budget tables; migration 62 adds the instance-global budget scope (rules, request holds, per-model usage buckets, audit, policy-revision triggers) with no user reference; migration 63 adds one audited, instance-local default member profile without changing existing assignments; migration 64 enforces the account-backoff scope when `model_id` is NULL and removes the legacy `model_unavailable` rows that carry no model identity. Migration 65 adds scoped tool grants; migration 66 adds personal-upstream grants and bindings; migration 67 adds bounded security-event aggregates; migration 68 extends that event-code constraint for legacy shared-key refusals while preserving existing rows and indexes. Migration 69 adds the operator routing policy overlay — a singleton revision plus exposure mode, per-model enablement, and metadata overrides — where a stored row is an explicit override and absence inherits the configuration baseline and then the upstream catalog fact. Migration 70 widens the budget window vocabulary from day/month to day/five-hour/week/month by rebuilding each constrained table, adds the period tables that anchor a five-hour and a week window, and records each window start on both reservation tables. Migration 71 adds commercial plan bundles, their per-model per-window limits, and one assignment per user; assignment materializes ordinary budget rules plus a policy-profile assignment in one transaction so admission keeps exactly one evaluator. Migration 72 adds the pending registration store, the selector-plus-digest email token store, and one nullable verification override that inherits the configured baseline when it is NULL. Migration 73 rebuilds `security_events` to add the three registration event codes, copying every row and both indexes. Migration 74 adds the tariff state and revision tables, the immutable settlement record, the delivery state machine, and three nullable snapshot columns on `requests`. Migration 75 adds the prepaid ledger: append-only postings, the trigger-maintained balance cache with its non-negative floor, per-account spending settings, plan periods with one open period per account, reservation splits that snapshot an admission, and the absolute grant columns on `commercial_plans`. Migration 76 adds the payment boundary: recorded payment consent, top-up requests keyed by the posting that crossed the threshold, auto-top-up columns on the settings row, and a unique rail reference on plan periods. Migration 77 adds the three optional member rate ceilings (concurrent requests, requests per minute, requested tokens per second) to authorization profiles, where a NULL means inherit. Migration 78 adds the member spend preference with its acknowledgement instant and lazy expiry to the account settings row, the snapshotted `spend_order` on reservation splits, and the designated prepaid tier on `policy_state`. Migration 88 rebuilds `security_events` to add `payment_grant_rejected` and `operator_service` to its event-code and principal-kind vocabularies, copying every row and both indexes. Migration 89 scopes the billing-ledger source and plan-period rail-reference unique indexes by `account_id` for payment replay. Migration 90 (`0090_capacity_policy.sql`) adds the `capacity_policy` table keyed by `key_kind` (`provider`, `provider_model`, `account`) with the target-specific CHECK, integer `max_concurrent`, `queue_depth`, `wait_budget_ms`, and `enabled`, a unique key index, and insert/update/delete triggers that advance
`routing_policy_state`. Migration 91 (`0091_billing_diagnostic.sql`) adds the
four bounded billing diagnostic tables (`billing_diagnostic_refresh`,
`billing_diagnostic_progress`, `billing_diagnostic_findings`, and
`billing_diagnostic_snapshot`). The four billing diagnostic tables are derived
and non-authoritative: the refresh singleton records the active pass id and
liveness timestamp, progress records each of the three scans' keyset cursor and
partial aggregate, findings store at most 16 bounded mismatch rows keyed by
pass id, and the snapshot singleton stores only a complete pass's counts and
findings with completion database time. Scan transactions update cursor,
partial aggregate, and findings atomically under a pass-id fence (`FOR UPDATE`
on PostgreSQL; the serialized writer on SQLite); only completion upserts the
snapshot. No trigger, foreign key, or authoritative table is added or changed,
and every read is a bounded keyset page or singleton lookup. No configuration
leaf controls page size, freshness, abandonment, or finding count. Schema
history is never rewritten or renumbered, and the SQLite v1-v91
migrations and `checksums.json` remain immutable. `MigrationRunner::run` keeps
the `_migrations` ledger, rejects unknown versions and ledger-name mismatches,
and refuses migration marked read-only. SQLite applies all pending migrations
in one atomic transaction. PostgreSQL validates the embedded PostgreSQL
checksum manifest, takes the fixed session advisory lock, re-reads
`_migrations` after the lock, applies each pending PostgreSQL migration in its
own transaction with its ledger row, and removes the lock before the lease
returns. The frozen v87 baseline, PostgreSQL-only v88 coordination migration, paired
v89 security-event CHECK migration, M015's paired v90 payment-replay
migration, M003's paired v91 capacity-policy migration, and M035's paired v92
billing-diagnostic migration live under `rust/assets/db/postgres/` with the
PostgreSQL `checksums.json`; the logical manifest head is v91. Restore validation additionally checks the staged ledger
against this inventory.

Migration 79 (`0079_public_site_content.sql`) creates `public_site_state` and
`public_site_pages`, and adds `commercial_plans.listed_publicly` with a hidden default. The
state table stores the stats switch, currency label, and nullable branding overrides; the page
table contains the fixed slug set and bounded page fields. A stored value overrides its configured
`[public_site]` leaf; absence inherits the configured baseline and then the embedded default.
The content module writes each `user_admin_audit` row in the same transaction as its mutation.

Migration 80 (`0080_public_site_appearance.sql`) alters that same `public_site_state`
singleton with nullable columns only: a bounded `theme` name and one `#rrggbb`-checked colour
column per palette role. It adds no table and rewrites no row, so an absent column means
"inherit"; the appearance is read per request and is not bound to a generation. The theme name
resolves through the bundled catalogue the console uses, and every stored colour is a seed for
the same readability derivation the theme's own colours go through.

The public stats repository projections are separate from the dashboard's, and there are two of
them: a week aggregated from `usage_rollups` over every key dimension except the model, and a
day scanned from `requests` so the percentiles survive. Both group per-model figures by model ID
alone and are served from one process cache.
Its stored switch defaults off, so no public stats are read or published until an operator enables
it.

`users`, `user_credentials`, and `user_access_state` hold usernames, password
hashes, downstream roles, token digests, scopes, and explicit transition state.
The initial admin and first personal token are committed atomically. Backups
therefore carry the identity records and non-recoverable credential digests;
plaintext passwords and API tokens are never stored.
On a brand-new schema, migration entrypoints record `fresh_uninitialized`;
onboarding can complete bootstrap after an interrupted setup, and a keyless
fresh listener refuses to start. Existing databases start in
`legacy_unmigrated` and retain their configured authentication until local
identity initialization. Migration 56 adds opaque `web_sessions` with
session-token and CSRF digests, expiry, idle-use, and revocation state; password
reset revokes sessions in the same transaction as the credential revocation.
Request rows keep a nullable historical `user_id` without a foreign key, so
disabling or removing a local user cannot erase request attribution. New
authenticated publications snapshot the user, credential/session ID, auth
epoch, and principal kind in the same publication transaction. Internal
semantic selector rows carry a parent proxy request ID and are excluded from
logical user history queries. `identity::recent_user_requests` uses the
`(user_id, started_at DESC, id DESC)` index, clamps reads to 500 rows, and
returns content-free request facts.

`model_policy` owns migration-58 profile and exact-model policy access. Policy
mutations advance the singleton revision in the same SQLite transaction;
database triggers also advance it when user state, role, or auth epoch changes.
The bounded process cache checks that revision before serving a new request,
then retains an immutable policy snapshot for the admitted request. Exact
instance denial has highest precedence, followed by user override, assigned
profile rule, and the role-safe default. Policy state remains separate from
provider topology and provider-account quota.

`user_budget` keeps downstream budget enforcement separate from upstream
`reservations`, `AccountQuota`, and provider scoring. Daily and monthly windows
use UTC calendar boundaries. Publication checks exact user/model and
user-aggregate rules and inserts an active hold in the same transaction as the
request/attempt/provider reservation; a concurrent last-slot request cannot
pass on a stale preflight. Retries extend that logical hold without
incrementing its request count. Rules carry an explicit `hard`/`estimated`
enforcement mode (migration 61; pre-existing rows are estimated, promotion is
an explicit admin operation): estimated holds keep the request-size token
projection and fallback microdollars, while hard holds reserve the admission
worst case (input bound plus caller output cap, cost converted at the
operator-configured `[providers.<id>.budget]` tariff) and record the bound
plus price provenance on the reservation row. Unbounded output, unknown tariff,
or arithmetic overflow denies with `BudgetNotEnforceable` before any upstream
submission. Attempt facts are idempotently retained, and
terminal finalization settles one daily and one monthly usage bucket in the
same transaction that terminalizes the request. Unknown usage consumes the
remaining estimate and increments explicit unknown counters; provider-reported
usage above a hard hold is settled visibly, never clamped. Instance-global
ceilings (`instance_budget`) reuse the same hold formulas and the M008 tariff
trust boundary in the same publication transaction: global rules aggregate
across per-model usage rows with bounded indexed sums (no full history scan
under the gate), retries extend without consuming a second request, and
settlement folds the shared attempt rows. Instance rows carry no user
reference, so user disable/delete preserves history; with no matching
instance rule, publication takes no instance hold and writes no instance rows.
Provider-reported,
locally estimated, and reservation-fallback microdollars remain distinct in the
user rollup. Rule changes retain an actor/version/mode audit row. `GET
/api/user-budget` returns only the authenticated user's data unless an active
admin asks for a target `user_id`; each rule reports its enforcement mode.
Migration 60 adds `user_admin_audit`, a
bounded, secret-free actor/action/target record written transactionally with
user, token, and profile administration mutations.

## Publication and finalization transactions

Durable publication prepares its deterministic routing-decision row before acquiring the gate (persistence M002): `PreparedRoutingDecisionRow` in `coordinator/publication.rs` serializes exclusion/selected-score facts from the borrowed selection snapshot, and only those minimal owned facts enter the worker transaction. Publication and durable finalization use named `TransactionKind::{Publication, Finalization, Other}` entry points; the public `with_transaction` API and the single gate are unchanged. Hot statements inside those two transactions, including the budget SQL they already run, are prepared through the worker connection's bounded statement cache; the gate, WAL, and `NORMAL` synchronous level are unchanged.

## Passive checkpoint maintenance (M001)

`Database::checkpoint_maintenance` runs on the same gate/worker with a crate-private `CheckpointMaintenancePolicy` (soft WAL-frame threshold, default 256) and returns `CheckpointMaintenanceOutcome` (`not_due` / `gate_busy` / `below_threshold` / `checkpointed` plus scalar frame counts): idle ticks perform no SQLite work (in-memory durable-transaction watermark), busy-gate ticks defer via `try_acquire`, and `PRAGMA wal_checkpoint(PASSIVE)` runs only when the soft threshold is due (`NOOP` observation otherwise). The 1000-page `wal_autocheckpoint` ceiling stays the hard fallback; no checkpoint work runs inside publication/finalization code, and no public config/CLI/HTTP surface is added. The task polls every 60s (`CHECKPOINT_POLL_INTERVAL_S`); feature-only overrides follow Plan 239 rules (validated at startup, absent from ordinary builds).

## Qualification diagnostics (Plans 238/239, tooling only)

Persistence M007 adds a second topology only behind the non-default
`qualification-dedicated-checkpointer` feature and the startup-only
`EGGPOOL_QUALIFICATION_DEDICATED_CHECKPOINTER=1` switch. The ordinary build,
the diagnostics feature alone, and M007 with the switch off retain one
connection, gate, and worker. Enabled mode adds one private connection used
only for bounded PASSIVE checkpoint maintenance; successful commits coalesce
through the existing supervised checkpoint task. The primary connection
retains `wal_autocheckpoint=1000`; the dedicated connection uses
`wal_autocheckpoint=0`. This is qualification instrumentation, not a supported
operator setting or a production topology decision. See the M007 plan and
closure record for evidence and disposition.

Plan 238's `scripts/qualification_sbc.py --diagnose-publication-storage` waits for task quiescence, runs bounded sequential native finite requests, and retains only scalar page-size/checkpoint-sequence facts. Plan 239's `qualification-db-diagnostics` feature adds a bounded 256-entry in-memory collector (`RECORD_CAPACITY`, `sqlite-db-phase.v1`) keyed by transaction kind with monotonic sequence numbers; `EGGPOOL_QUALIFICATION_WAL_AUTOCHECKPOINT_PAGES` (`0..=100000`) applies once at startup and never enters `Config`, reload policy, or production defaults. The authenticated `/api/stats/runtime` projection exposes the snapshot only in feature builds. Plan 240 authorizes no runtime change: single connection/gate, WAL/NORMAL, existing ownership, and the passive maintenance boundary stay as-is pending a reviewed design.

Persistence M008 adds the non-default `qualification-persist-journal`
qualification build and startup-only `EGGPOOL_QUALIFICATION_PERSIST_JOURNAL`
toggle. In candidate mode it requires a file-backed writable WAL/NORMAL
baseline, selects PERSIST directly, applies EXTRA, and makes the existing
checkpoint task return `not_applicable` without querying WAL. The feature and
toggle do not change ordinary configuration or storage defaults. The SBC
runner requires a fresh child database under `--diagnostic-database-dir` for
both control and candidate; this remains physical qualification tooling only.
Its separate `EGGPOOL_QUALIFICATION_WORKER_IO_ATTRIBUTION` cohort reads only
the SQLite worker's `/proc/thread-self/io` `write_bytes` scalar around each
transaction and retains bounded kind aggregates; the result is excluded from
latency acceptance.

## M004 checkpoint context

Persistence M004 (`plans/closure/persistence/004-status.md`) collected 14 accepted Pi 5 / ext4 / MMC artifacts and rejected the periodic 60s/256 strategy on the target class: three 60-request phase runs showed maxima of 1709 ms, 561 ms, and 10 943 ms with foreground publication `COMMIT` owning 522 ms–10.9 s of automatic-checkpoint work, and ordinary 30-sample benchmarks cannot complete against the runner's 5 s per-request timeout. The M001 mechanism is retained as additive-safe with no retune; persistence M003's event-assisted wake was separately rejected and reverted after transferring 1.88–3.30 s stalls into finalization gate wait. M007's dedicated-checkpointer qualification and M008's PERSIST/EXTRA qualification were both rejected after Pi 5/MMC evidence. Production remains one connection/gate/worker on WAL/NORMAL; see [M007 closure](../plans/closure/persistence/007-pi5-qualification.md) and [M008 closure](../plans/closure/persistence/008-status.md) for their dispositions.

## Invariants

- One connection, one serialized gate, one worker; WAL/NORMAL; caller-owned transactions.
- Migrations immutable and checksum-pinned; unknown or mismatched ledgers fail closed.
- `backup_to` is a primitive; orchestration, validation, and restore stay in `operations/backup.rs`.
- PostgreSQL shared-coordination transactions acquire their sorted session
  advisory locks before `BEGIN` so the `SERIALIZABLE` snapshot follows the
  lock wait; unlock is reverse-order and an unlock or partial-acquire failure
  discards the lease.
- Startup reconciliation repairs only covered states; ambiguity never resolves silently.
  Covered budget states: active user/instance holds and active billing
  reservation splits on interrupted requests are released without folding usage
  or posting ledger entries; settled holds, settled/released splits, usage
  buckets, cached balances, and attempt-usage facts are never mutated by
  reconciliation.

## Verification

```bash
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_c010 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_finalization -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r008 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_read_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o002 -- --test-threads=1
```
