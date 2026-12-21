# Public Deployment Milestone 063 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/063-security-event-payment-codes-schema-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-63--security-event-payment-code-schema-corrective`

Repository baseline reviewed: `52dbd62b` (the implementation and closure are the commit that carries this record).

Implementation commits or pull requests:

- The commit that carries this record — the paired SQLite v88 and generated PostgreSQL v89 migrations, the frozen v87 CHECK override and incremental generator, the manifest/runtime-manifest/checksum updates, the Rust inventory updates, the tooling guards, the route-payment evidence, this closure record, the implementation plan, the roadmap rows, and the registry rows.

## 1. Executive finding

Milestone 063 is closed. The inbound credit route's refusal path records
`payment_grant_rejected` with principal kind `operator_service` on the existing
security-event sink, and the event store and sink already parsed both values,
but the `security_events` CHECK vocabularies did not admit them. On a refused
operator credential the bounded flush therefore failed its batch write and
counted the batch dropped, so neither SQLite nor PostgreSQL persisted the
event the route claimed to record.

The gap is now closed on both backends. SQLite migration v88 rebuilds
`security_events` in the existing v73 pattern, adding the two values, copying
every row and id, and recreating both indexes. Generated PostgreSQL migration
v89 drops and re-adds `security_events_chk_1` and `security_events_chk_4`
with the widened lists. The frozen v87 PostgreSQL baseline keeps its original
CHECK expressions through frozen overrides in the generator, so the 087
baseline and 088 coordination migrations remain byte-identical; the logical
schema manifest is version 88 and validates against a live v88 SQLite schema;
the runtime manifest records 88 migrations; and the PostgreSQL migration
inventory is 087–089 with matching checksums.

The route-level payment test now records two rejected events and finds them
after the flushed database is reopened. No route, response field,
configuration leaf, dependency, or runtime behavior was changed beyond the
two closed vocabulary values.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The SQLite `security_events` CHECK vocabularies admit `payment_grant_rejected` and `operator_service` | rust/assets/db/migrations/0088_security_event_payment_codes.sql:16-41 | pass | The v88 rebuild carries the 16 event codes and 5 principal kinds. |
| The SQLite v88 rebuild preserves every row, id, and both indexes | rust/assets/db/migrations/0088_security_event_payment_codes.sql:46-65 | pass | Rows copy with ids; the old table is dropped, renamed, and both indexes recreated. |
| The PostgreSQL v89 constraints admit both new values | rust/assets/db/postgres/089_security_event_payment_codes.sql:5-11 | pass | Generated migration replaces `security_events_chk_1` and `security_events_chk_4`. |
| SQLite v1–v87 and PostgreSQL 087/088 remain byte-identical | scripts/generate_postgres_schema.py:41 | pass | Frozen v87 CHECK overrides keep the baseline reproducible; git diff shows only checksums.json changed among tracked PostgreSQL files. |
| The logical schema manifest is schema version 88 and widens both CHECK expressions | rust/assets/db/schema_manifest.json:2 | pass | The two expressions are at rust/assets/db/schema_manifest.json:7447 and rust/assets/db/schema_manifest.json:7459. |
| The SQLite migration head is 88 with 88 checksum entries | rust/src/db/migrations.rs:469 | pass | The ledger entry is at rust/assets/db/migrations/checksums.json:90; the runtime manifest count is 88 at rust/assets/runtime-manifest.json:61. |
| The PostgreSQL migration inventory is 087–089 with matching checksums | rust/assets/db/postgres/checksums.json:5 | pass | The head is asserted by rust/src/db/schema_manifest.rs:1523 and rust/src/db/schema_manifest.rs:3355. |
| Generator regeneration reproduces the committed artifacts | rust/assets/db/postgres/089_security_event_payment_codes.sql:1-11 | pass | uv run python scripts/generate_postgres_schema.py --check reported that PostgreSQL schema artifacts match generated output. |
| The manifest validates against a live v88 SQLite schema | rust/src/db/schema_manifest.rs:3363 | pass | cargo test --lib db::schema_manifest passed 3 tests with 1 ignored. |
| A refused operator credential persists two rejected events | rust/tests/server_payments.rs:343 | pass | cargo test --test server_payments passed 5 tests; the test records one event per missing and wrong credential and asserts two after reopening the flushed database. |
| The tooling guards align the manifest vocabulary with the migrations | tests/tooling/test_persistence_boundary.py:289 | pass | The focused tooling run passed 12 tests; test_postgres_schema_generation.py:139 also asserts the incremental migration and the absence from the baseline. |
| PostgreSQL migration cases run against a live PostgreSQL service | rust/tests/postgres_migrations.rs:325 | not run | EGGPOOL_TEST_POSTGRES_URL is unset on this macOS host; the two PostgreSQL test binaries reported pass after every case returned early without connecting, and no live migration is claimed. |
| Full default/no-default check, strict Clippy, serial workspace suite, tooling suite, release-doc validation, dependency policy, and whitespace checks pass | rust/tests/server_payments.rs:306 | pass | All commands are listed in section 4 and exited 0; the full workspace suite exited 0 with every test binary reporting ok. |
| Documentation states the v88 SQLite head and the v87/v88/v89 PostgreSQL chain | AGENTS.md:59-60 | pass | architecture/deep-dive-database.md:87-90, docs/deployment.md:408-410, architecture/deep-dive-on-prem-user-access.md:574, and architecture/overview.md:409 state the same facts. |

## 3. Production implementation evidence

- The SQLite migration `rust/assets/db/migrations/0088_security_event_payment_codes.sql`
  follows the v73 rebuild pattern. Its table definition
  (`rust/assets/db/migrations/0088_security_event_payment_codes.sql:13-44`)
  adds `payment_grant_rejected` to the 16-value `event_code` CHECK
  (`:16-33`) and `operator_service` to the 5-value `principal_kind` CHECK
  (`:35-41`); it copies every row and id (`:46-50`), drops the old table,
  renames the replacement (`:52-53`), and recreates
  `security_events_window_unique` and `security_events_recent` (`:55-65`).
  Its SHA-256 is appended to `rust/assets/db/migrations/checksums.json:90`.
- The generated PostgreSQL migration
  `rust/assets/db/postgres/089_security_event_payment_codes.sql` drops
  `security_events_chk_1` and `security_events_chk_4` and adds the widened
  CHECKs (`:5-11`). Its checksum is in
  `rust/assets/db/postgres/checksums.json:5` alongside the 087 and 088
  entries, and it is the only PostgreSQL migration the schema generator adds.
- In `scripts/generate_postgres_schema.py`, `BASELINE_CHECK_OVERRIDES` (`:41`)
  freezes the v87 `security_events` CHECK expressions so `render_schema`
  reproduces the 087 baseline byte for byte; `render_security_event_payment_codes`
  (`:1300`) renders v89 from the manifest; and `generated_files` (`:1361`)
  returns the three generated files plus the checksums ledger. The 087 and
  088 tracked files are unchanged by this commit.
- The logical manifest `rust/assets/db/schema_manifest.json` is schema version
  88 (`:2`), with the widened CHECK expressions at `:7447` and `:7459`.
  The runtime manifest records the new schema-manifest checksum (`:8`) and
  `schema_migration_count: 88` (`:61`).
- The inventory and live-schema authorities are updated in
  `rust/src/db/schema_manifest.rs` (88-migration and 3-PostgreSQL-migration
  assertions at `:233` and `:1523`; the v88 head test at `:3321`; the v89
  PostgreSQL head test at `:3355`; the live-schema validation test at `:3363`)
  and in `rust/src/db/migrations.rs:469`. The migration, build, compatibility,
  and PostgreSQL inventory test files were updated to the same counts.
- The event store and sink were already aware of both values:
  `rust/src/server/payments.rs:43-46` records
  `SecurityEventCode::PaymentGrantRejected` with
  `SecurityPrincipalKind::OperatorService`; `rust/src/security_events.rs:47` and
  `:131` declare the variants, `:87` and `:149` map them to their strings, and
  `rust/src/db/domains/security_events.rs:73` owns the insert. The flush
  transaction and the route's mount, auth, body limit, and refusal behavior
  are unchanged.
- The tooling guards cover the paired change:
  `tests/tooling/test_persistence_boundary.py:227` checks the manifest against
  the 88-migration authority and `tests/tooling/test_persistence_boundary.py:289`
  checks the payment vocabulary in the manifest;
  `tests/tooling/test_postgres_schema_generation.py:29` checks the generated
  files, checksums, and the incremental migration's constraint statements.
- Documentation updated with the schema facts: `AGENTS.md:59-60`,
  `architecture/deep-dive-database.md:87-90`,
  `architecture/deep-dive-database.md:341`,
  `docs/deployment.md:408-410`,
  `architecture/deep-dive-on-prem-user-access.md:574`, and
  `architecture/overview.md:409`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test server_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test schema_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib db::schema_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib db::migrations -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run python scripts/generate_postgres_schema.py --check
uv run pytest tests/tooling/test_persistence_boundary.py tests/tooling/test_postgres_schema_generation.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
cargo deny --manifest-path rust/Cargo.toml check advisories bans licenses sources
cargo tree --manifest-path rust/Cargo.toml -i russh
git diff --check
```

### Results

- `cargo fmt ... --check`: exit 0.
- `cargo clippy` (default and no-default): exit 0 in both modes.
- `cargo check --no-default-features`: exit 0.
- `server_payments`: 5 passed, 0 failed.
- `schema_manifest`: 3 passed, 0 failed.
- `build_manifest`: 4 passed, 0 failed.
- `database_compatibility`: 15 passed, 0 failed.
- `db::schema_manifest` library tests: 3 passed, 1 ignored, 0 failed.
- `db::migrations` library tests: 2 passed, 0 failed.
- `schema_manifest_postgres`: 2 passed, 0 failed in 0.00s — the PostgreSQL cases return early because `EGGPOOL_TEST_POSTGRES_URL` is unset; no live PostgreSQL schema validation ran.
- `postgres_migrations`: 8 passed, 0 failed in 0.01s — every PostgreSQL migration case returns early because `EGGPOOL_TEST_POSTGRES_URL` is unset; no live apply or upgrade ran.
- Full serial workspace suite: exit 0; every test binary reported `test result: ok` with no failures.
- `generate_postgres_schema.py --check`: reported "PostgreSQL schema artifacts match generated output."
- Focused tooling run: 12 passed.
- Full tooling run: 626 passed, 1 skipped.
- `validate_release_docs.py`: status pass, 7 docs checked.
- `cargo deny ... check advisories bans licenses sources`: advisories ok, bans ok, licenses ok, sources ok.
- `cargo tree -i russh`: `russh v0.62.7` through `eggress-transport-ssh v1.0.12` and `eggress-outbound v1.0.12` to `eggpool v0.8.3`.
- `git diff --check`: exit 0.
- `git diff --stat rust/assets/db/postgres/`: only `checksums.json` changed among tracked files; the 087 and 088 SQL files are not modified and the v89 file is newly added.

## 5. Invariant review

- One logical schema authority holds: the manifest is version 88 and
  validates against a live v88 SQLite schema, the SQLite head is 88, and the
  PostgreSQL inventory is 087–089 with matching checksums.
- Paired migrations: the SQLite v88 rebuild and the PostgreSQL v89 constraint
  replacement both exist; no unpaired schema change was made.
- History is immutable: SQLite v1–v87 and PostgreSQL 087/088 are byte-identical
  to the baseline, enforced by the frozen v87 CHECK overrides and the existing
  checksum ledgers.
- The event vocabulary remains closed: the 16 event codes and 5 principal
  kinds are the exact current enum values, and no free-text field was added.
- The event row remains secret-free: only the closed code, outcome, principal
  kind, aggregate window/count, and optional user id are stored.
- The route's mount condition, middleware exemption, constant-time credential
  comparison, 4 KiB body limit, refusal categories, idempotency, and payment
  semantics are unchanged.
- No route, response field, configuration leaf, dependency, or runtime behavior
  changed. Default/no-default check and strict Clippy stay green in both modes.

## 6. Failure and recovery review

- **Migration failure.** Each migration is transactional; a failure before
  commit leaves the prior schema and no partial table. The v88 rebuild copies
  rows inside the migration transaction.
- **Restart.** A committed v88 row set survives restart; the migration ledger
  records version 88 once and never re-runs; a new security-event insert uses
  the widened vocabulary on both backends.
- **Concurrent migrators.** PostgreSQL keeps its advisory lock and SQLite keeps
  its single gate; no new writer, connection, or gate was introduced.
- **Crash during flush.** The event flush transaction is all-or-nothing. A
  persisted aggregate survives; an unpersisted batch is counted dropped as it
  was before this milestone. The milestone removes only the CHECK failure for
  the two expected values.
- **Invalid input.** A row carrying a value outside the closed vocabularies is
  still refused by the CHECK constraint; the widening admits only the two
  values the existing handler already produces.
- **Verification interruption.** The migrations, manifest, tests, plan,
  roadmap, registry, and this record are committed together; no closure
  artifact is left without its plan and registry state.

## 7. Migration and compatibility review

- SQLite migration 88 and PostgreSQL migration 89 are additive; neither
  renumbers nor edits historical migrations. The SQLite checksum ledger gains
  the 0088 entry and the PostgreSQL ledger keeps 087/088 and adds 089.
- A v87 SQLite database upgrades to v88 by the rebuild; a v87 or v88
  PostgreSQL database upgrades by v89. Row ids, existing rows, and both
  indexes are preserved.
- The logical schema changes only the two closed vocabularies; no table,
  column, index, trigger, or foreign key changes. Existing event rows remain
  valid and existing code that reads them is unaffected.
- The route, response shapes, configuration, dependencies, and payment/ledger
  semantics are unchanged. Rolling back the code would need a new migration,
  not an edit to v88 or v89; no data migration reversal is required for a
  normal upgrade.

## 8. Security review

- The handler still compares the operator credential in constant time and
  returns category-only details; the change adds no response content and no
  new auth path.
- The new principal kind marks the operator's own service; it stores no
  credential, token, prompt, body, IP address, or username. The row still
  contains only the closed code, outcome, principal kind, aggregate fields,
  and optional user id.
- The event vocabulary stays closed and is enforced by the database CHECK
  constraints on both backends, so an unknown code or principal cannot be
  persisted through a direct insert or a future caller.
- No evidence in this record or in the tests contains a real secret; the test
  uses distinctly named synthetic values and asserts they do not appear in
  responses, pages, or security-event rows.
- The route's unauthenticated surface is not widened: a missing or wrong
  credential still returns 401 and leaves the posting, plan-period, audit, and
  balance state unchanged.

## 9. Documentation and operations

- `AGENTS.md:59-60` and `AGENTS.md:150` state the v1–v88 SQLite chain and
  the frozen v87 baseline, the PostgreSQL-only v88 coordination schema, and
  the paired v89 security-event CHECK migration.
- `architecture/deep-dive-database.md:87-90`, `:272-277`, and `:341` state
  the v88 manifest, the frozen v87 baseline, the incremental v89 migration,
  and the 88-entry checksum inventory.
- `docs/deployment.md:408-410` states the PostgreSQL baseline, coordination,
  and v89 chain and the current SQLite schema manifest at v88.
- `architecture/deep-dive-on-prem-user-access.md:574` lists migration 88
  `security_event_payment_codes` and its two new values.
- `plans/implementation/public-deployment/063-security-event-payment-codes-schema-corrective.md`,
  the roadmap §12 row for milestone 63, and `plans/registry.md` were updated
  in the same commit as this record.
- No operator procedure or configuration leaf was added; the change is
  transparent to an operator except that a refused credit credential now
  persists the documented security event.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The PostgreSQL migration and schema tests did not run against a live PostgreSQL service on this host because `EGGPOOL_TEST_POSTGRES_URL` is unset. | The generated v89 migration, its checksum, and the constraint definitions are covered by the generator check and the inventory tests, but no live PostgreSQL apply, existing-v87 upgrade, or constraint-behaviour check ran here. | Run `cargo test --test postgres_migrations` and `cargo test --test schema_manifest_postgres` with a PostgreSQL service and `EGGPOOL_TEST_POSTGRES_URL` set; CI requires it. |
| low | A security-event flush failure still drops the batch and counts the events as dropped, as it did before this milestone. | The two expected payment-boundary values now persist; a different database failure still drops that batch without a retry path. | No action for this milestone; a retry/durability design for the event writer would be separate work. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 063 is closed. The paired schema gap is fixed on both backends,
the manifest and runtime inventory are consistent at v88, and the route-level
payment evidence passes. The deferred live PostgreSQL migration run remains a
truthful local limitation recorded in section 4 and section 10; CI or an
operator run with a PostgreSQL service is the future evidence. No new
dependency, route, field, configuration leaf, or runtime behavior was added.

## 12. Registry updates

`plans/registry.md`, the source roadmap, the implementation plan, and this
record are updated in the same commit: the plan header reads
`Status: implemented`; the roadmap adds the milestone 63 body and its §12 row
as closed with this closure record; the registry adds the M063 row to the
public-deployment plan table and the recently-closed table, updates the
public-deployment subsystem row to include M063, and states the paired schema
facts. No historical closure record is rewritten.
