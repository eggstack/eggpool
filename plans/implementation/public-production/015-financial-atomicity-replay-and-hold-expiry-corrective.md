# Public Production Milestone 15 — Financial atomicity, replay-key scope, and hold-expiry corrective

Status: implemented

Repository baseline: `6c6913b8` (branch
`feat/auto-20261217-281a7a49`), schema head v88. This milestone adds one
paired migration and advances the schema head to v89.

Corrective pass over:

- `plans/implementation/public-production/004-port-money-budget-and-admission-persistence.md`
- `plans/closure/public-production/004-status.md`
- `plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md`
- `plans/closure/public-production/006-status.md`

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-15--financial-atomicity-replay-key-scope-and-hold-expiry-corrective`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` —
  budgets and prepaid balances are strictly transactional, one schema
  authority owns migrations, plan periods and ledger postings are idempotent,
  and no lease or cache decides money.
- `plans/000-long-term-specification.md#4-protocol-and-compatibility` — no
  public request shape, payment status, or response vocabulary changes.
- `plans/000-long-term-specification.md#6-non-goals` — no SQL transpiler, no
  automatic SQLite-to-PostgreSQL data conversion, and no second accounting
  implementation.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md`
  — prepaid grants, plan allowances, operator payment references, and
  idempotent grant/period facts.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`
  — settlement records, shortfall durability, replay, and the operator
  payment boundary.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`
  — one schema authority, immutable applied migrations, checksums, and paired
  SQLite/PostgreSQL migrations.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md`
  — strict transactional monetary state; no lease, cache, or stale read
  decides a debit, credit, refund, or settlement.

Primary class: invariants

## 1. Objective

Close three financial correctness gaps left by M004 and M006:

1. `settle_usage` selects a reservation split by `request_id` alone and does
   not condition on `state = 'active'` or an unexpired hold. A released or
   expired split can still be settled, a conflict can post and then update
   the wrong state, and the final update has no row-count guard. Settlement
   must be atomic with exactly one active/unexpired split and must leave a
   non-active/expired split untouched.
2. Ledger and plan-grant replay keys are not account-scoped. The ledger
   unique index on `(source_kind, source_id, bucket, kind)` and the plan-period
   unique `rail_reference` index omit `account_id`, and top-up/plan replay
   lookups search by source or rail reference alone. Two accounts that reuse
   the same operator reference can collide or replay the wrong grant.
3. Active-hold calculations in the user and instance budget domains omit
   the hold expiry predicate even though the ledger's own active-hold helper
   checks it. `settle_usage`, active-hold sums, and concurrency counts must
   use the same one database UTC bound and exclude expired holds; the shared
   helper is owned by M013, not duplicated here.

M015 adds one paired migration for the index scope, updates the schema
manifest/checksums/generator and pinned schema expectations, and adds
SQLite/PostgreSQL regression evidence. It does not change the public payment
API, provider transport, capacity permits, leadership/finalization,
personal-upstream boundaries, or M009 qualification.

## 2. Why this milestone is ready

M004 and M006 are closed, ADR-0014, ADR-0015, ADR-0042, and ADR-0043 are
accepted, and there is no hard dependency. M013 owns the one shared
synchronous `database_utc_now` helper and PostgreSQL validation interface;
M015 consumes the UTC helper for hold expiry and does not create a second
clock or URL validator. M015's schema work is independent of M013's behavior
work, and M016's documentation/ignored-count correction is soft on the v89
schema head and follows this migration rather than redefining it.

### Why earlier verification missed it

- `rust/src/db/domains/billing_ledger.rs:404-539` locks the account and
  reads the split with `row_lock_clause()`, but the query at `:414-417` has
  only `WHERE request_id = ?1`; it does not select `state` or `expires_at`, and
  the update at `:510-515` has only `WHERE request_id = ?1`. The M004
  concurrency case settles an active split and checks replay, but never
  settles a released or expired split or checks that a guarded update
  changed exactly one row.
- `rust/src/db/domains/billing_ledger.rs:278-291` already excludes expired
  splits in `active_holds`, while `user_budget.rs:768-818` and
  `instance_budget.rs:678-772` sum reservations with `status = 'active'` and
  no `expires_at` predicate. The budget tests exercised active rows, not a
  row that had crossed the database-clock expiry boundary.
- `rust/assets/db/migrations/0075_prepaid_ledger.sql:33-34` creates the
  ledger unique index without `account_id`, and
  `0076_payment_boundary.sql:59-62` creates the plan-period rail-reference
  index without `account_id`. `billing_payments.rs:174-188,205,249-258` and
  `billing_ledger.rs:1033-1053,1093-1111` look up replay by source or rail
  reference without the account. `rust/tests/server_payments.rs:408-489`
  covers only one account and one purpose; it cannot observe a cross-account
  collision or an account/purpose mix.
- The schema generator pins schema version 88 and emits only `087`, `088`,
  and `089` (`scripts/generate_postgres_schema.py:29-35,1359-1405`); a
  paired index-scope change was not exercised, so no migration/parity test
  could catch the missing account column.

## 3. Current implementation evidence

At `6c6913b8`:

- `rust/src/db/domains/billing_ledger.rs:404-539` `settle_usage` selects
  `account_id, plan_microdollars, prepaid_microdollars, period_id,
  overflow_enabled, spend_order` by `request_id` only, computes debits, posts
  through `insert_posting`, and then updates `billing_reservation_splits` by
  `request_id` only. `release_split` at `:528-538` guards
  `state = 'active'`; it has no expiry predicate and does not coordinate
  with a settle that already selected the row without a state/expiry check.
- `rust/src/db/domains/billing_ledger.rs:278-291` filters
  `state = 'active' AND expires_at > datetime('now')` for active holds, using
  a repeated current-time expression. `user_budget.rs:768-818` and
  `instance_budget.rs:678-772` select active reservations without that
  expiry filter; the instance concurrency count at `:748` is also based only
  on `status = 'active'`.
- `rust/src/db/domains/billing_payments.rs:174-188,205,249-258` looks up a
  top-up by `source_kind = 'payment' AND source_id = ?1 AND bucket =
  'prepaid' AND kind = 'topup'` without `account_id`, and after a replay
  conflict queries `billing_plan_periods` by `rail_reference` alone.
  `billing_ledger.rs:1033-1053,1093-1111` repeats the same account-free
  ledger/period lookups for plan grants. `open_plan_period` at `:1056-1071`
  relies on the unique rail-reference index, which is global.
- `rust/assets/db/migrations/0075_prepaid_ledger.sql:33-34` and
  `0076_payment_boundary.sql:59-62` are applied immutable migrations and
  therefore cannot be edited; the only valid change is a new paired migration
  that drops and recreates the indexes with the account column.
- `scripts/generate_postgres_schema.py:29-35` pins `SCHEMA_VERSION = 88`,
  `POSTGRES_BASELINE_VERSION = 87`, `POSTGRES_COORDINATION_VERSION = 88`,
  and `POSTGRES_EVENT_CODES_VERSION = 89`, and `generated_files()` emits
  only the baseline, coordination, and event-code files plus checksums.
  `rust/assets/db/schema_manifest.json` is at `schema_version: 88`.

## 4. Invariants that must not regress

- A request is settled at most once. Settlement must condition on one split
  that is `state = 'active'` and unexpired at the one database UTC bound,
  and the guarded state transition must affect exactly one row. A released,
  settled, missing, or expired split returns no `UsageOutcome`, writes no
  ledger posting, and changes no split state. A conflict after the guard
  rolls back every posting in the transaction; it does not post first and
  leave a partial settlement.
- Active split settlement still uses the snapshotted plan/prepaid split and
  spend order, still records a shortfall when the active hold is exceeded,
  and still preserves the prepaid non-negative floor. `release_split` still
  releases only an active split without posting. Concurrent settle/release
  has one winner; the loser changes no money and no state.
- Every replay identity is scoped by account and purpose. The ledger unique
  key includes `account_id` with `source_kind`, `source_id`, `bucket`, and
  `kind`; the plan-period unique rail reference includes `account_id`; every
  replay lookup and post-conflict recheck includes the same account scope.
  A same-account/same-purpose/same-amount replay is a no-op; a different
  amount is a conflict; another account with the same source/rail reference
  is independent; a top-up and a plan grant in the same account remain
  distinct purposes.
- One database-clock instant is used per settlement or active-hold result.
  All active-hold sums and concurrency counts exclude an expired reservation
  using that explicit bound; no node-local clock, repeated `datetime('now')`,
  or SQLite-only expression decides expiry. M013 owns the helper; M015 does
  not create another clock owner.
- SQLite keeps its one connection/gate/worker, WAL/NORMAL, and immutable
  v1–v88 migration chain. PostgreSQL keeps its frozen `087` baseline,
  `088` coordination migration, and `089` event-code migration. A new
  SQLite `0089` and generated PostgreSQL `090` are append-only and paired;
  no historical migration, checksum entry, or schema object is rewritten
  except the new index definition in the new migration.
- No public request/response shape, status code, payment route, schema
  manifest version outside v89, configuration leaf, route, dependency, or
  runtime/ceiling change. Strict Clippy remains `-D warnings`; all Rust
  tests run serially with `--test-threads=1` and synchronize on database
  rows/barriers, never fixed sleeps.

## 5. Scope

### In scope

- `rust/src/db/domains/billing_ledger.rs`: guard `settle_usage` on active,
  unexpired split and exact affected-row count; use the shared UTC bound;
  keep `release_split` active-state semantics and make concurrent
  settle/release atomic.
- `rust/src/db/domains/user_budget.rs` and `instance_budget.rs`: add the
  shared UTC expiry predicate to every active-hold sum and concurrency count;
  keep budget rule, reservation, shortfall, and window semantics unchanged.
- `rust/src/db/domains/billing_payments.rs` and the ledger replay queries:
  add `account_id` to every replay lookup/recheck; keep purpose separated by
  `bucket`/`kind` and the plan-period table.
- New SQLite migration
  `rust/assets/db/migrations/0089_payment_replay_account_scope.sql` and
  generated PostgreSQL migration
  `rust/assets/db/postgres/090_payment_replay_account_scope.sql`: drop and
  recreate the two account-unscoped unique indexes with `account_id`; no
  table rebuild or data rewrite.
- `scripts/generate_postgres_schema.py`, `rust/assets/db/schema_manifest.json`,
  SQLite/PostgreSQL checksum ledgers, and all pinned schema-version,
  migration-count, parity, and inventory expectations.
- Focused SQLite/PostgreSQL financial, migration, schema, and concurrency
  tests; `docs/payment-boundary.md` and affected architecture/database
  documentation; a future closure record.

### Explicitly out of scope

- Changing payment routes, request/response payloads, operator billing
  procedures, cardholder data, settlement endpoints, or public payment
  figures.
- Providing a new charging policy for usage after hold expiry; expired or
  released splits are simply not settled and no new ledger posting is
  invented. Existing active-hold shortfall behavior remains.
- Changing the ledger trigger/balance-cache design, adding a second ledger,
  or editing migration `0075`, `0076`, `087`, `088`, or `089`.
- M013's PostgreSQL TLS/startup/test-gating/UTC helper implementation;
  M014's leadership/finalization/personal-upstream work; M016's boundary
  guard/docs/changelog/ignored-count work; M017's capacity permits.

## 6. Required production changes

**Guarded settlement and release.** In `billing_ledger::settle_usage`:

- Obtain one `now` through M013's shared database UTC helper inside the
  existing transaction.
- Lock/select the split by `request_id` with a predicate requiring
  `state = 'active'` and `expires_at > datetime(?N, 'unixepoch')`; read the
  snapshotted account/plan/prepaid/period/overflow/spend-order values. If no
  row matches, return `Ok(None)` (the existing no-split outcome) with no
  posting, no shortfall, and no state change. The caller must treat that as
  no active hold to charge, not as a successful settlement that licenses a
  retry loop.
- Compute debits only from that matched active split and post through the
  existing idempotent `insert_posting` path.
- Update the split with `WHERE request_id = ?1 AND account_id = ?2 AND state =
  'active' AND expires_at > datetime(?N, 'unixepoch')`; require exactly one
  affected row. If the count is zero, return an error from the closure so
  the transaction rolls back all postings and the requested state change;
  do not update a settled/released/expired row.
- Keep `release_split` as `UPDATE ... WHERE request_id = ?1 AND state =
  'active'`, but route both settle and release through the same account lock
  and row-lock clause so a concurrent settle/release has one winner. An
  expired active split may be released (cleanup does not move money); it may
  not be settled.

**Account-scoped replay keys.** Add one paired migration:

- SQLite `0089_payment_replay_account_scope.sql` drops and recreates
  `idx_billing_ledger_postings_source` on
  `(account_id, source_kind, source_id, bucket, kind)` and drops and recreates
  `idx_billing_plan_periods_rail_reference` on
  `(account_id, rail_reference) WHERE rail_reference IS NOT NULL`. Both names
  stay stable; only their columns change. No table is rebuilt, no row is
  rewritten, and the old broad uniqueness is a superset of the new constraint,
  so existing data remains valid.
- PostgreSQL `090_payment_replay_account_scope.sql` is generated from the
  updated manifest with the corresponding `DROP INDEX`/`CREATE UNIQUE INDEX`
  statements in the same pairing; do not hand-transpile the whole schema.
- Update `scripts/generate_postgres_schema.py`: `SCHEMA_VERSION = 89`,
  keep baseline 87, coordination 88, and event-codes 89, add the generated
  PostgreSQL payment-replay migration at version 90, add its renderer to
  `generated_files()`, and leave the frozen baseline/coordination/event
  renderers and their bytes unchanged. Run the generator's `--write` mode,
  then its `--check` mode.
- Update `rust/assets/db/schema_manifest.json` to `schema_version: 89` and
  the two unique index definitions; update the SQLite checksum ledger with
  the new `0089` entry and the PostgreSQL checksum ledger with the new `090`
  entry without changing existing entries. Update every pinned schema-head,
  migration-count, schema-parity, and migration-inventory expectation.
- Update every replay lookup and post-conflict recheck in
  `billing_payments.rs` and `billing_ledger.rs` to include `account_id`
  alongside the purpose key (`bucket`/`kind` for ledger postings and
  `billing_plan_periods` for plan grants). A lookup must never search by
  `rail_reference` or `source_id` alone. Keep top-up/plan purpose distinct;
  a same reference used for a top-up and a plan grant in one account must
  still be two independent operations.

**Consistent active-hold expiry.** Use M013's one synchronous
`database_utc_now` helper and explicit bounds:

- In `billing_ledger::active_holds`, replace `datetime('now')` with an
  explicit bound computed once through the shared helper.
- In `user_budget::held_window` and `instance_budget::rules_exceeded` (and
  every active-reservation sum or concurrency count they expose), add
  `expires_at > datetime(?N, 'unixepoch')` and compute the bound once from
  the shared helper; an expired reservation contributes zero requests,
  tokens, cost, and concurrency.
- Keep the existing half-open window projection, model/member scope, and
  concurrency count rules otherwise unchanged. Do not edit the request hold
  insertion or release semantics beyond the shared bound.

## 7. Ordered work packages

### Work package A — Guard settlement/release and rollback on conflict (db/tests)

Intent: a released, settled, or expired split can never post or change state
through `settle_usage`, and a concurrent settle/release has one winner.

Required changes: active/unexpired row lock and update predicates, one
shared UTC bound, affected-row check with transaction rollback, and focused
settle/release tests.

Acceptance evidence: released/expired split returns no outcome and leaves
postings/split unchanged; an active split settles once with the existing
split math and shortfall; a concurrent release/settle pair leaves exactly
one terminal state and no double posting; a deliberately removed guard
fails the regression.

### Work package B — Add paired replay-scope migration and regenerate schema authority (schema/tooling)

Intent: account and purpose scope is enforced by the database, not only by
callers, while historical migrations remain immutable.

Required changes: SQLite `0089`, generator support and generated PostgreSQL
`090`, manifest v89, checksum entries, generator checks, and pinned schema
inventory/parity updates.

Acceptance evidence: generator `--check` passes; fresh SQLite and PostgreSQL
migrations create the scoped indexes; old checksums/migrations remain
byte-identical; manifest/schema parity passes on both backends; a deliberate
account-unscoped index fails parity/inventory tests.

### Work package C — Scope all payment/plan replay lookups and tests (db/tests)

Intent: the same reference across accounts is independent and a top-up and
plan grant in one account remain distinct purposes.

Required changes: account predicates in `billing_payments.rs` and
`billing_ledger.rs` replay lookups/rechecks; extend one-account tests to
cross-account and cross-purpose cases.

Acceptance evidence: same account/same purpose/same amount replays; changed
amount conflicts with no posting or period change; another account applies
independently; top-up and plan with the same reference both apply; a
concurrent duplicate per account yields one effect.

### Work package D — Apply one UTC bound to every active-hold calculation (db/tests)

Intent: expired holds do not occupy budget or concurrency and a single
settlement/query uses one clock value.

Required changes: consume M013's shared helper in `billing_ledger.rs`,
`user_budget.rs`, and `instance_budget.rs`; add explicit expiry predicates
and static/functional boundary tests.

Acceptance evidence: an expired reservation contributes zero to user and
instance request/token/cost/concurrency sums; an active reservation at the
same boundary contributes; no affected SQL contains direct `datetime('now')`;
the helper query text is shared, not duplicated.

### Work package E — Documentation, registry, and closure (planning)

Intent: the payment idempotency and schema claims match the scoped keys and
settlement guard.

Required changes: `docs/payment-boundary.md` idempotency/account-scope
wording, affected database architecture paragraphs with schema v89, roadmap
and registry status, and future
`plans/closure/public-production/015-status.md`.

Acceptance evidence: docs match the migration and replay behavior; plan,
roadmap, and registry agree; closure cites focused, serial, tooling,
migration, and PostgreSQL evidence with local/disposable scope; no
historical closure or migration is rewritten.

## 8. Failure, cancellation, restart, contention semantics

- Settlement checks the active/unexpired split under the account lock and
  row-lock clause, then posts and conditionally updates in one transaction.
  If the update changes zero rows, every posting and update in that
  transaction rolls back. A cancelled settlement rolls back; a retry after
  commit sees the settled split and returns no outcome without posting again.
- A released or expired split cannot be settled; its cleanup release path
  can still transition an active expired split to released without money
  movement. Settle and release racing on the same active split serialize
  on the lock and row guard; exactly one state transition wins and no
  posting is left behind by the loser.
- A replay lookup is per account and purpose. A duplicate after commit is a
  no-op; a conflicting amount is refused before any posting/period/audit
  change; a database failure rolls back. A restart sees the same durable
  unique indexes and replay result. No lease or cache stands in for the
  unique index.
- An expired hold is excluded from active sums and concurrency at one
  database UTC bound; a database-clock read failure aborts the operation
  rather than falling back to node time. Existing shortfall durability for
  an active hold that is exceeded remains unchanged.
- SQLite failures keep the single gate and transaction semantics; PostgreSQL
  failures keep the existing pool/cancellation rollback ownership. Tests use
  independent connections/barriers and bounded timeouts, never fixed sleeps.

## 9. Compatibility and migration

This is a paired append-only schema change under ADR-0042. SQLite adds exactly
one migration after the immutable `0088_security_event_payment_codes.sql`;
PostgreSQL adds exactly one generated migration after the immutable `089`
event-code migration. The `087` baseline and `088` coordination migration
remain byte-identical, as do the existing entries in both checksum ledgers.
The manifest advances to v89 and the generated schema/checksum check must
pass; no data conversion, table rebuild, downgrade, dual write, or backend
fallback occurs.

Existing request, payment, plan, budget, and settlement APIs keep their shapes
and status semantics. The only database-visible change is that replay keys
are account-scoped and settlement requires an active unexpired hold. A
previously global operator reference used by two accounts now has one
operation per account; within an account, purpose remains distinct. A
released/expired split that was previously erroneously settleable now
returns no outcome and remains untouched, which is the fail-closed financial
behavior.

## 10. Required tests

- `rust/src/db/domains/billing_write_path_tests.rs` (or the existing
  billing write-path test target): active split settles once with the
  existing plan/prepaid/overflow/shortfall math; released split returns
  `None` with no postings; expired split returns `None` with no postings
  and no state change; replay of a settled split returns no second posting;
  a concurrent release/settle pair has one winner; a guard-removed build
  fails the regression.
- `rust/tests/server_payments.rs`: same-account top-up replay by rail
  reference is a no-op for the same amount and a conflict for a changed
  amount; a second account with the same reference applies independently;
  a plan grant and a top-up with the same reference in one account remain
  distinct; a same-account plan-period replay returns the same period and a
  changed amount conflicts. Extend the existing one-account coverage rather
  than replacing it.
- `rust/tests/postgres_concurrency.rs` or the focused PostgreSQL financial
  target: independent sessions race a top-up, a plan period, and a
  settle/release pair; each account has exactly one effect per replay key,
  two accounts do not collide, and a released/expired split never posts;
  synchronization uses observable rows/barriers, not sleeps.
- User/instance budget tests: an expired reservation contributes zero to
  request, token, cost, and concurrency active sums, while an active
  reservation at the same database-clock boundary contributes; both domains
  use M013's shared helper; static guard finds no direct `datetime('now')`
  in the affected active-hold statements.
- Migration/schema tests: SQLite fresh migration to v89; PostgreSQL fresh
  migration to `090` with `EGGPOOL_TEST_POSTGRES_URL`; both scoped indexes
  exist with the expected columns and partial predicate; `0075`/`0076`/`087`
  /`088`/`089` remain immutable; SQLite/PostgreSQL checksum manifests and
  schema-manifest parity pass; generator `--check` passes; a deliberately
  account-unscoped index or stale manifest fails.
- Full serial workspace, strict Clippy default/no-default, tooling guards,
  and release-document validation where applicable; no test fixed sleeps.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/generate_postgres_schema.py --check
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

With `EGGPOOL_TEST_POSTGRES_URL` set to a disposable PostgreSQL database,
run `postgres_migrations`, `schema_manifest_postgres`,
`postgres_configuration`, `postgres_concurrency`, and the `persistence_contract`
targets with `--ignored --test-threads=1` and the exact helper filter owned
by M013. A local disposable database is evidence of the selected run only,
not hosted-CI or representative-hardware evidence.

## 12. Documentation updates

- `docs/payment-boundary.md` — replay/idempotency scope is account plus
  purpose; a same reference across accounts is independent; top-up and plan
  grant are distinct purposes; expired/released reservations are not settled.
- `architecture/deep-dive-billing.md` — settlement active-state/expiry guard,
  account-scoped replay, and active-hold expiry semantics; keep the
  transaction/shortfall boundary consistent.
- `architecture/deep-dive-database.md` — schema v89 and the paired `0089` /
  `090` migration/index scope; M016 owns the broader persistence-facade
  correction and must preserve these facts.
- `plans/subsystems/public-production-roadmap.md` and `plans/registry.md` —
  milestone/status and v89 schema state when closure is recorded; future
  `plans/closure/public-production/015-status.md`.
- `CHANGELOG.md` under `[Unreleased]` only if the operator-visible replay or
  settlement correction warrants an entry; do not edit released sections.

## 13. Acceptance criteria

- `settle_usage` settles only one active, unexpired split; released/expired/
  missing splits produce no posting and no state change; an update conflict
  rolls back all postings; concurrent settle/release has one winner; active
  split math/shortfall/prepaid floor are unchanged.
- Every ledger/plan-grant replay key, lookup, and post-conflict recheck is
  account-scoped and purpose-distinct; cross-account same references do not
  collide; same-account replays/conflicts behave correctly.
- Every active-hold request/token/cost/concurrency sum excludes expired
  reservations using one explicit database UTC bound from M013's helper; no
  direct `datetime('now')` remains in those active-hold statements.
- SQLite `0089` and PostgreSQL `090` exist, are paired/generated, and are the
  only new migrations; schema manifest is v89; existing migrations and
  checksum entries are immutable; generator/parity/inventory tests pass.
- Focused, full serial, strict Clippy, no-default, tooling, migration, and
  selected PostgreSQL tests pass with no fixed sleeps; docs/roadmap/registry
  agree; no public payment shape or M009 claim changes.

## 14. Stop conditions

Stop and report rather than improvise when: the active-unexpired settlement
requires a new charging policy for usage after hold expiry; the replay scope
needs an account identity not present in a posting/period row; a migration
would need to rewrite an existing table or edit `0075`, `0076`, `087`, `088`,
or `089`; the generator cannot produce a paired `090` without changing the
frozen baseline/coordination/event-code bytes; the UTC helper requires
duplicating M013 or changing M014's lease clock; or the work expands into
M016 documentation/ignored-count evidence or M017 capacity wiring.

## 15. Closure evidence required

The closure record must contain: guarded settle/release/expiry tests and
baseline-failing evidence; cross-account and cross-purpose replay tests on
SQLite and PostgreSQL; active-hold expiry tests for user and instance
budgets with one UTC bound; migration/checksum/manifest/parity/generator
results showing v89 and `0089`/`090` with older migrations unchanged;
focused, full serial, strict Clippy, no-default, tooling, and selected
PostgreSQL commands with pass/fail/ignored counts and environment scope;
documentation/roadmap/registry diffs; and the statement that no public
payment API, historical closure, or M009 claim was changed.

## 16. Handoff notes

- M013 owns the shared synchronous database UTC helper; consume it, never
  copy its SQL into `billing_ledger.rs`, `user_budget.rs`, or
  `instance_budget.rs`.
- `0075`, `0076`, `087`, `088`, and `089` are applied history. Add only
  SQLite `0089` and generated PostgreSQL `090`; never edit the old index
  definitions in place.
- Keep purpose separation in `bucket`/`kind` and `billing_plan_periods`;
  do not collapse top-up and plan replay into one key.
- A released/expired split is not settled and no posting is invented; keep
  active-split shortfall behavior and prepaid non-negative floor.
- Use M013's `--ignored` PostgreSQL test selection and helper filter; all
  Rust tests run with `--test-threads=1`; no fixed sleeps or secrets.
- M015 status, roadmap section 12, and registry move together; M016's schema
  documentation/ignored-count correction follows the v89 head without
  altering M015's migration facts. M009 stays blocked.
