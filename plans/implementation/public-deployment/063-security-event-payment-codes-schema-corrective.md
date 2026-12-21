# Public Deployment Milestone 063 — Security-event payment-code schema corrective

Status: implemented

Repository baseline: `52dbd62b` (branch `feat/auto-20261217-281a7a49`), schema head v88.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-63--security-event-payment-code-schema-corrective`
- `plans/subsystems/public-deployment-roadmap.md#4-current-state`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` —
  items 8 (secret-free diagnostics), 11 (single-instance local authority), and
  12 (identity-bound policy and accounting)
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative`
- `plans/000-long-term-specification.md#6-non-goals`

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`
  — one logical schema authority; SQLite keeps its immutable v1–v87 history and
  future schema changes are paired SQLite and PostgreSQL migrations with parity
  coverage.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`
  — the operator's inbound credit confirmation and its refusal behavior;
  unchanged.
- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md`
  — the operator's configured credential guards the credit route; unchanged.
- No new ADR: the milestone adds two closed-vocabulary values and an audit
  principal to the existing `security_events` contract.

Primary class: invariant

## 1. Objective

Close the paired-schema gap `public-production` M011's route evidence
exposed.

`rust/src/server/payments.rs:43` records a refused operator credential as
`SecurityEventCode::PaymentGrantRejected` with
`SecurityPrincipalKind::OperatorService` on the existing security-event sink.
The event store and the sink already accept both values
(`rust/src/security_events.rs:47`, `:131`). The SQLite v88 `security_events`
CHECK vocabularies and the frozen v87 PostgreSQL baseline's CHECK constraints
admit neither, so the bounded flush cannot persist either event: the batch write
fails, the batch is counted as dropped, and a refused credential leaves no
durable row on either backend.

This milestone adds the two values to both schemas. It rebuilds
`security_events` in SQLite migration v88 using the same table-rebuild pattern
v73 used, adds PostgreSQL migration v89 to replace the two named CHECK
constraints, freezes the v87 CHECK expressions so the generated baseline stays
non-breaking, updates the logical schema manifest, runtime manifest, checksums,
and migration inventory tests, and adds a guard keeping the manifest vocabulary
aligned with the migrations.

## 2. Why this milestone is ready

No hard dependency is open. The `security_events` table, its two CHECK
constraints, its rebuild precedent (v73), the generated PostgreSQL baseline
(v87), coordination tables (v88), and the incremental PG migration mechanism
already exist at this baseline; ADR-0042 is accepted and fixes the shared
schema authority. The route test that exposed the gap already exists
(`rust/tests/server_payments.rs`), and the manifest, migration, and tooling
guards are present.

This is a corrective pass over schema scope delivered by
`public-deployment` M006/M007 and by the security-hardening event store. It
reopens nothing those milestones delivered and changes no route, field, event
code handling, or runtime behavior beyond the two already-used vocabulary
values.

## 3. Current implementation evidence

- `rust/src/server/payments.rs:43` records `SecurityEventCode::PaymentGrantRejected`
  with `SecurityEventOutcome::Denied` and
  `SecurityPrincipalKind::OperatorService` through `state.record_security_event`.
- `rust/src/security_events.rs:47` declares `PaymentGrantRejected` and
  `:67`/ `:87` map it to `payment_grant_rejected`; `:131` declares
  `OperatorService` and `:140`/ `:149` map it to `operator_service`.
  The sink and writer accept them without a local vocabulary restriction.
- `rust/assets/db/migrations/0088_security_event_payment_codes.sql:13` rebuilds
  `security_events` with the extended vocabularies; the previous migration head
  did not admit either value. The flush insert lives at
  `rust/src/db/domains/security_events.rs:73`.
- `rust/assets/db/postgres/087_postgres_baseline.sql` carries the v87
  `security_events_chk_1` and `_chk_4` CHECK expressions, neither of which
  admits the two new values; `rust/assets/db/postgres/089_security_event_payment_codes.sql:5`
  is the incremental migration that replaces them.
- `scripts/generate_postgres_schema.py:41` holds the frozen v87 check
  vocabulary in `BASELINE_CHECK_OVERRIDES`; the incremental v89 renderer
  produces the new file and `generated_files` returns the three generated files
  plus the checksums ledger (`scripts/generate_postgres_schema.py:1361`).
- `rust/assets/db/schema_manifest.json:2` now carries schema version 88;
  the two `security_events` CHECK expressions at `:7447` and `:7459` list the
  two new values.
- `rust/assets/runtime-manifest.json:8` pins the schema-manifest checksum and
  `:61` records `schema_migration_count: 88`;
  `rust/assets/db/migrations/checksums.json:90` lists
  `0088_security_event_payment_codes.sql` with its SHA-256;
  `rust/assets/db/postgres/checksums.json:5` lists the v89 migration with its
  SHA-256 and the ledger keeps the 087/088 entries.
- The existing guards cover the boundary:
  `tests/tooling/test_persistence_boundary.py:227` checks the manifest/v88
  migration alignment and `:289` checks the payment vocabulary;
  `tests/tooling/test_postgres_schema_generation.py:29` checks the generated
  files and checksums; `rust/tests/postgres_migrations.rs:325` checks the two
  PostgreSQL CHECK definitions after the v89 migration.

## 4. Invariants that must not regress

- SQLite v1–v87 migrations and the PostgreSQL `087` baseline and `088`
  coordination migration stay byte-identical; only additive migration `0088` and
  generated incremental `089` are added. Checksum entries are added for the new
  files and never altered for old ones.
- The `security_events` row shape, both indexes, id and row copying, and the
  event writer/coalescer behavior are unchanged. No event is silently dropped or
  rewritten; existing rows keep their ids.
- One logical schema authority remains: the manifest is frozen at version 88,
  matches the live SQLite v88 schema, and the PostgreSQL baseline plus
  coordination plus incremental migration stays a parity of the same logical
  schema.
- The event vocabulary stays closed. The two values added are exactly the ones
  the existing handler and enum already name; no new event code beyond them and
  no free-text field is added.
- Every record remains secret-free: a security-event row stores only the closed
  code, outcome, principal kind, aggregate window/count, and optional user id; it
  never stores a credential, token, prompt, body, IP address, or username.
- The route itself, its mount condition, middleware exemption, authorization
  comparison, body limit, idempotency, and refusal categories are unchanged.
- No route, response field, configuration leaf, dependency, or runtime behavior
  changes.
- Full default/no-default check, strict Clippy, serial workspace suite, tooling
  suite, and release-doc validation stay green; PostgreSQL live migration
  results are recorded truthfully and never claimed when the service is absent.

## 5. Scope

### In scope

- SQLite migration `0088_security_event_payment_codes.sql` rebuilding
  `security_events` with the two new values, copying rows and ids, and
  recreating both indexes, with its checksum entry.
- PostgreSQL incremental migration
  `089_security_event_payment_codes.sql` replacing
  `security_events_chk_1` and `security_events_chk_4` with the widened
  vocabularies, with its checksum entry.
- Generator changes: frozen v87 baseline CHECK overrides, the incremental v89
  renderer, the three-file generation and checksum map, and the contiguity
  checks.
- Schema manifest, runtime manifest, SQLite and PostgreSQL migration counts and
  head assertions, and the affected migration/inventory tests.
- Tooling guards for the manifest/migration alignment and the incremental
  migration checks, and documentation updates that state the v88 and v89 schema
  facts.

### Explicitly out of scope

- Adding any other event code, outcome, principal kind, column, index, table, or
  trigger; changing the event store's writer, channel, retention, or view.
- Rewriting or renumbering any historical migration, any existing checksum entry,
  or the frozen PostgreSQL baseline.
- Editing the route, middleware, auth comparison, body limit, payment payload,
  settlement or ledger behavior; changing the schema for any other table.
- Beginning PostgreSQL migration v90, new coordination schema, or a schema
  version adoption beyond v88.
- Claiming live PostgreSQL migration results without a PostgreSQL service;
  editing `plans/closure/public-deployment/010-status.md` or the old
  public-deployment roadmap.

## 6. Required production changes

**SQLite v88 rebuild.** Add
`rust/assets/db/migrations/0088_security_event_payment_codes.sql` following
the v73 table-rebuild pattern: create `security_events_v88` with the widened
`event_code` and `principal_kind` CHECK vocabularies, copy every column and
id from `security_events`, drop the old table, rename the replacement, and
recreate `security_events_window_unique` and `security_events_recent`.
Append the file's SHA-256 to `rust/assets/db/migrations/checksums.json`.

**PostgreSQL v89 constraint replacement.** Update
`scripts/generate_postgres_schema.py` so the payment-codes renderer generates
`rust/assets/db/postgres/089_security_event_payment_codes.sql`, which drops
and re-adds `security_events_chk_1` (event_code) and
`security_events_chk_4` (principal_kind) with the widened lists. Keep the
v87 baseline rendering byte-identical by freezing the two original CHECK
expressions in `BASELINE_CHECK_OVERRIDES`, so regeneration reproduces
`087_postgres_baseline.sql` and `088_coordination_tables.sql` unchanged.
Update the PostgreSQL checksums ledger to list the 087, 088, and 089 files.

**Manifest and inventory.** Update
`rust/assets/db/schema_manifest.json` to schema version 88 with the two
`security_events` CHECK expressions widened, update
`rust/assets/runtime-manifest.json` with the new schema-manifest checksum and
`schema_migration_count: 88`, and update the SQLite head/PG head assertions
and test names in `rust/src/db/schema_manifest.rs`,
`rust/src/db/migrations.rs`, `rust/tests/build_manifest.rs`,
`rust/tests/schema_manifest.rs`, `rust/tests/schema_manifest_postgres.rs`,
`rust/tests/postgres_migrations.rs`, and
`rust/tests/database_compatibility.rs`.

## 7. Ordered work packages

### Work package A — The paired migrations

Intent: make both schemas accept the payment boundary's two values without
rewriting history.

Required changes: add the SQLite v88 rebuild and checksum entry; add the frozen
v87 baseline overrides, incremental PostgreSQL v89 renderer, generation map,
and checksums entry.

Acceptance evidence: `uv run python scripts/generate_postgres_schema.py --check`
reports the artifacts match; `git diff` shows `087` and `088` byte-identical;
the SQLite migration list is contiguous through 88 and the PostgreSQL list is
087–089; the v88 migration preserves row ids and both indexes.

### Work package B — Manifest, inventory, and generator truth

Intent: keep one schema authority and its count/head assertions consistent.

Required changes: update the schema manifest, runtime manifest, SQLite/PG
inventory assertions and tests, and the generator's contiguity/version
constants.

Acceptance evidence: `cargo test --lib db::schema_manifest`,
`db::migrations`, `schema_manifest`, `build_manifest`, and
`database_compatibility` pass; the manifest validator reports schema version 88
and the live SQLite schema validates; the PostgreSQL head is 89 with three
migration ledger rows.

### Work package C — Guards, route evidence, and docs

Intent: ensure the gap stays closed and the documentation states the schema
truthfully.

Required changes: add/extend the tooling guards that check the v88 manifest
alignment and the v89 incremental migration; keep the route-level test
asserting two `payment_grant_rejected` / `operator_service` events; update
`AGENTS.md`, `architecture/deep-dive-database.md`,
`architecture/deep-dive-on-prem-user-access.md`, and
`docs/deployment.md` where they state the schema head.

Acceptance evidence: `cargo test --test server_payments` passes with two
rejected events after reopening the flushed database; the tooling guards pass and
fail against a deliberate manifest/migration perturbation; release-doc validation
passes; no secret or raw error text appears in the evidence.

## 8. Failure, cancellation, restart, contention semantics

- **Migration failure.** Each migration runs in its own transaction; a failure
  before commit leaves the prior schema and no partial table. The SQLite rebuild
  copies rows only inside the migration transaction.
- **Restart.** A committed v88 row set survives restart; the migration ledger
  records 88 once and never reruns; a fresh `security_events` insert uses the
  widened vocabulary on both backends.
- **Concurrent migrators.** The PostgreSQL advisory lock continues to serialize
  migration runs; the SQLite single gate serializes the process's own migrations.
  No new writer or second gate is introduced.
- **Crash during flush.** The event flush transaction is all-or-nothing; a
  persisted aggregate survives, and an unpersisted one is counted dropped as
  today. The widened schema does not change the sink, flush, or retention.
- **Invalid input.** A row whose values are outside the closed vocabularies is
  still refused by the CHECK constraint; no free-text code or principal is
  admitted.
- **Verification interruption.** The schema changes and their documentation are
  committed together; an interrupted closure-record commit is completed as one
  unit, never leaving a closure record without its plan/roadmap/registry rows.

## 9. Compatibility and migration

- SQLite v1–v87 and PostgreSQL 087/088 stay immutable and byte-identical;
  v88 and v89 are additive and paired. The migration ledger and checksums
  entries are appended, not rewritten.
- The logical schema is unchanged except the two closed vocabularies; no column,
  table, index, trigger, or foreign key changes. A v87 database upgrades to v88
  by the v88 rebuild, and a v87/v88 PostgreSQL database upgrades by v89.
- The security-event store's contract is unchanged; existing rows and their
  event codes remain valid, and the two new values are additive.
- No configuration leaf, route, response shape, dependency, or runtime behavior
  changes. No rollback of data is required; a rollback of the code needs the
  schema migration reversal to be handled as a new migration, not an edit.

## 10. Required tests

- SQLite migration inventory and checksum tests, the live v88 manifest
  validation, and the schema-manifest/boundary tests.
- PostgreSQL inventory and migration tests (empty-to-head, existing-v87 upgrade,
  version-ahead refusal, concurrent migrators, rollback cases) when a
  PostgreSQL service is available; record the absence truthfully.
- Tooling guards: `test_persistence_boundary.py`,
  `test_postgres_schema_generation.py`, and the generator `--check`.
- Route-level payment tests: missing and wrong bearer each persist one
  `payment_grant_rejected` event with `operator_service` and no posting,
  period, audit, or balance change; the reopened database shows two events.
- Full default/no-default check, strict Clippy, serial workspace suite, tooling
  suite, release-doc validation, and `git diff --check`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test server_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib db::schema_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib db::migrations -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test schema_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run python scripts/generate_postgres_schema.py --check
uv run pytest tests/tooling/test_persistence_boundary.py tests/tooling/test_postgres_schema_generation.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

## 12. Documentation updates

- `AGENTS.md` — the SQLite v1–v88 and PostgreSQL baseline/coordination/v89
  schema facts.
- `architecture/deep-dive-database.md` — the v88 schema authority, the
  88-entry checksum ledger, the frozen v87 baseline plus incremental v89
  migration, and the migration 88 description.
- `architecture/deep-dive-on-prem-user-access.md` — migration 88 table row.
- `docs/deployment.md` — the PostgreSQL baseline/coordination/v89 and current
  SQLite schema-manifest statement.
- `plans/closure/public-deployment/063-status.md`, the
  `public-deployment` roadmap §12 row, and `plans/registry.md` in the same
  commit; the implementation plan header is set to `implemented` with them.

## 13. Acceptance criteria

- The SQLite `security_events` CHECK vocabularies admit
  `payment_grant_rejected` and `operator_service`; the PostgreSQL v89
  constraints admit both; both migrations preserve rows, ids, and indexes and the
  prior history is byte-identical.
- The logical schema manifest is v88 with the widened vocabularies, the runtime
  manifest records 88 migrations, the SQLite head is 88 and the PostgreSQL head
  is 89 with all checksums matching.
- The route-level payment test persists two `payment_grant_rejected` /
  `operator_service` events on a refused credential and leaves posting, period,
  audit, and balance unchanged.
- Tooling guards, focused tests, full default/no-default check, strict Clippy,
  serial workspace suite, release-doc validation, and `git diff --check` pass;
  live PostgreSQL migration results are recorded truthfully as not run when no
  service is available.
- No route, field, configuration leaf, dependency, or runtime behavior changes
  beyond the two schema vocabularies; no historical closure record is rewritten.

## 14. Stop conditions

Stop and report rather than improvise when:

- a schema migration would edit or renumber a historical migration, change an
  existing checksum entry, or alter the frozen v87 baseline;
- the manifest/validator or migration inventory cannot be kept consistent
  without weakening or suppressing a guard;
- the change would need a new event code, principal kind, column, table,
  index, or trigger beyond the two existing values;
- the route's contract, mount condition, authorization, body limit, or
  settlement/payment semantics would need to change;
- the manifest generator would rewrite `087` or `088` instead of preserving
  them byte-identically;
- a required test fails and its fix lies outside the schema vocabulary, or a
  live PostgreSQL result is being claimed without a PostgreSQL service.

## 15. Closure evidence required

- Focused test results for the SQLite inventory, live v88 manifest validation,
  PostgreSQL inventory/migration tests (with absence recorded), schema-manifest,
  build-manifest, database-compatibility, and route payment tests.
- Generator `--check` output, the unchanged 087 and 088 verification, the
  checksum ledger contents, and the tooling guard results.
- Documentation updates and the closure record
  `plans/closure/public-deployment/063-status.md` with the
  requirement-to-evidence matrix, invariant/failure/compatibility/security
  reviews, and roadmap/registry updates.
- Exact commands and results (local vs CI vs PostgreSQL service) and
  confirmation that no secret or raw error leaked.

## 16. Handoff notes

- This is a corrective, not a new event store. Read the v73 rebuild migration
  before writing the v88 rebuild; keep the table shape exact.
- Do not freeze or edit the PostgreSQL baseline by hand. The frozen v87 CHECK
  overrides in the generator keep `087` byte-identical; only the incremental
  `089` carries the new vocabularies.
- The manifest's PostgreSQL migration count is 3 (087, 088, 089) and the SQLite
  migration count is 88; keep both test expectations and the runtime manifest
  aligned.
- PostgreSQL live migration tests skip silently when
  `EGGPOOL_TEST_POSTGRES_URL` is unset; record the skip truthfully as not
  run, never as a pass. In CI the variable is required and the test panics if it
  is missing.
- Run the Rust tests serially; do not commit secrets, endpoints, raw prompts, or
  customer data.
- If a guard fails, fix the bounded schema/manifest/test inconsistency it
  exposes; do not weaken or delete the guard.
