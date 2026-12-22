# Public Production Milestone 015 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/015-financial-atomicity-replay-and-hold-expiry-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-15--financial-atomicity-replay-key-scope-and-hold-expiry-corrective`

Repository baseline reviewed: `6c6913b8` (branch `feat-auto-20261217-281a7a49`), schema head v88; this milestone adds one paired migration and advances the schema head to v89.

Implementation commits or pull requests:

- Working-tree change set against `6c6913b8` — M015 implementation, the paired migrations, and this closure record land together in one corrective commit; no separate implementation commit precedes this record.

## 1. Executive finding

Milestone 015 is closed. `settle_usage` now selects only one active, unexpired reservation split under the account lock and row-lock clause, posts the existing plan/prepaid/overflow/shortfall math, and guards the final state update by affected-row count; a released, settled, missing, or expired split returns no outcome, writes no posting, and changes no state, and a conflict rolls back every posting in the transaction. Ledger and plan-grant replay keys are account- and purpose-scoped: the ledger unique index and the plan-period rail-reference unique index include `account_id`, and every replay lookup and post-conflict recheck carries the same account scope. Active-hold calculations in the user, instance, and ledger domains exclude expired holds using one database UTC bound from M013's shared helper.

The paired migration adds SQLite `0089_payment_replay_account_scope.sql` and generated PostgreSQL `090_payment_replay_account_scope.sql`, updates the schema manifest and checksum ledger to v89, and leaves the frozen PostgreSQL `087` baseline, `088` coordination migration, `089` event-code migration, and older SQLite migrations byte-identical. No public payment route, request/response shape, status code, operator billing procedure, or charging policy changed; a released or expired split is not settled and no post-expiry charging policy is invented. Public-production M009 remains blocked.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `settle_usage` settles only one active, unexpired split with an exact affected-row guard; released, settled, missing, or expired splits write no posting and change no state; a conflict rolls back all postings; concurrent settle/release has one winner | `rust/src/db/domains/billing_ledger.rs:278-291`, `rust/src/db/domains/billing_ledger.rs:405`, `rust/src/db/domains/billing_ledger.rs:419-420`, `rust/src/db/domains/billing_ledger.rs:510-571`, `rust/src/db/domains/billing_write_path_tests.rs:980` | pass | `settlement_ignores_missing_released_settled_and_expired_splits` covers the released/expired/missing/replay cases; the same test fails on baseline `6c6913b8` at the guarded assertion. |
| Active split settlement preserves the snapshotted plan/prepaid split, spend order, shortfall durability, and prepaid non-negative floor; `release_split` releases only an active split without posting | `rust/src/db/domains/billing_ledger.rs:278-291`, `rust/src/db/domains/billing_ledger.rs:405`, `rust/src/db/domains/billing_ledger.rs:518-519` | pass | The existing active-split math, overflow shortfall, and prepaid floor tests pass unchanged; the race between settle and release serializes on the account lock and row guard. |
| Every ledger and plan-grant replay identity is scoped by account and purpose; ledger unique keys include `account_id` with source kind/id, bucket, and kind; plan-period rail reference includes `account_id`; lookups and rechecks use the same scope | `rust/src/db/domains/billing_payments.rs:179`, `rust/src/db/domains/billing_payments.rs:208-210`, `rust/src/db/domains/billing_payments.rs:257-258`, `rust/tests/server_payments.rs:512` | pass | `payment_replay_keys_are_account_and_purpose_scoped` covers cross-account independence, same-account replay/conflict, and top-up versus plan-grant purpose separation on SQLite; selected PostgreSQL evidence covers the paired indexes and replay paths. |
| Every active-hold sum and concurrency count excludes expired reservations using one explicit database UTC bound from M013's helper; no node-local clock or direct `datetime('now')` decides expiry | `rust/src/db/domains/user_budget.rs:801`, `rust/src/db/domains/user_budget.rs:824`, `rust/src/db/domains/user_budget.rs:1188`, `rust/src/db/domains/user_budget.rs:1211`, `rust/src/db/domains/instance_budget.rs:687`, `rust/src/db/domains/instance_budget.rs:751`, `rust/src/db/domains/instance_budget.rs:774`, `rust/src/db/domains/billing_ledger.rs:287` | pass | `expired_user_hold_does_not_consume_rule_or_profile_concurrency`, `expired_instance_hold_does_not_consume_global_concurrency`, and the PostgreSQL `postgres_concurrency_expired_budget_holds` test pass; no second UTC helper was created. |
| One paired append-only migration adds SQLite `0089` and PostgreSQL `090` after the immutable v88/`089` history; schema manifest advances to v89, checksum ledgers update, and generator/parity/inventory checks pass | `rust/assets/db/migrations/0089_payment_replay_account_scope.sql:1`, `rust/assets/db/postgres/090_payment_replay_account_scope.sql:1`, `rust/src/db/schema_manifest.rs:3321`, `rust/src/db/schema_manifest.rs:3355`, `rust/src/db/schema_manifest.rs:3`, `scripts/generate_postgres_schema.py:29-37`, `tests/tooling/test_postgres_schema_generation.py:30`, `rust/tests/postgres_migrations.rs:652-659` | pass | The new migrations drop and recreate only the two account-unscoped unique indexes with `account_id`; no table rebuild, data rewrite, or historical migration/checksum change occurred. |
| PostgreSQL concurrency witnesses cover checked locking primitives and expired budget holds with observable synchronization and bounded timeouts | `rust/tests/postgres_concurrency.rs:198`, `rust/tests/postgres_concurrency.rs:216`, `rust/tests/postgres_concurrency.rs:252`, `rust/tests/postgres_concurrency.rs:662`, `rust/tests/postgres_concurrency.rs:994` | pass | Selected PostgreSQL 17.12 run: 11 passed, 1 helper filtered; includes `postgres_concurrency_expired_budget_holds` and `postgres_concurrency_checked_locking_primitives`. |
| Baseline-failing evidence reproduces the pre-fix settlement defect on `6c6913b8` | `rust/src/db/domains/billing_write_path_tests.rs:980`, `rust/src/db/domains/billing_write_path_tests.rs:1051`, Section 4 below | pass | Extracted baseline `6c6913b8`, copied the current billing-write-path test, adapted only the older transaction helper spelling, and ran `settlement_ignores_missing_released_settled_and_expired_splits`; it failed with 0 passed, 1 failed, 670 filtered at the assertion. |
| No public payment API, status code, route, operator billing procedure, configuration leaf, dependency, or charging policy changes; no historical closure or immutable migration is rewritten | `docs/payment-boundary.md:40-43`, `docs/payment-boundary.md:69-71`, `plans/closure/public-production/012-status.md:1` | pass | The change is limited to financial state transitions, replay index scope, active-hold expiry predicates, and their tests/docs; M012 and released changelog sections are unchanged. |
| Focused, default/no-default strict Clippy, isolated serial workspace, selected PostgreSQL, schema-generation, tooling, release-document, and whitespace gates pass | Section 4 below; `tests/tooling/test_postgres_schema_generation.py:30` | pass | Full default suite: 2,202 passed, 0 failed, 49 ignored across 137 binaries; schema-generation check and selected PostgreSQL targets passed with actual counts recorded below. |

## 3. Production implementation evidence

- `rust/src/db/domains/billing_ledger.rs` binds one database UTC bound through M013's shared helper, selects an active/unexpired split for settlement, posts the existing ledger effects, and updates the split state with an exact row-count guard. A zero-row update rolls back the whole transaction; released or expired splits return no outcome and do not post.
- `rust/src/db/domains/billing_payments.rs` scopes top-up and plan-grant replay lookups and post-conflict rechecks by account and purpose. `rust/src/db/domains/billing_ledger.rs` scopes ledger replay lookups by account; the plan-period replay path keeps rail references separately account-scoped.
- `rust/src/db/domains/user_budget.rs` and `rust/src/db/domains/instance_budget.rs` add the shared expiry predicate to every active-hold sum and concurrency count, using one database UTC bound per result.
- `rust/assets/db/migrations/0089_payment_replay_account_scope.sql` and the generated `rust/assets/db/postgres/090_payment_replay_account_scope.sql` drop and recreate the two unique indexes with `account_id`. `rust/src/db/schema_manifest.rs`, both checksum ledgers, `scripts/generate_postgres_schema.py`, and the schema generation/inventory tests move to v89 without rewriting older migrations.
- `rust/src/db/hot_statements.rs` carries the active-hold statement census for the changed SQL. `rust/src/db/domains/billing_write_path_tests.rs` covers active/released/expired/missing/replay/concurrent settlement; `rust/tests/server_payments.rs`, `rust/tests/on_prem_budgets.rs`, `rust/tests/on_prem_global_budgets.rs`, and `rust/tests/postgres_concurrency.rs` cover account/purpose replay and hold expiry on SQLite and PostgreSQL.
- `docs/payment-boundary.md`, `architecture/deep-dive-billing.md`, and `architecture/deep-dive-database.md` state account/purpose replay scope, active/expired settlement, the one UTC bound, and the paired v89 migration.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-full.XXXX)
XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/generate_postgres_schema.py --check
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Selected PostgreSQL commands used a fresh disposable local PostgreSQL 17.12 database through `EGGPOOL_TEST_POSTGRES_URL`; the URL is omitted because it is environment-only:

```bash
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --ignored --test-threads=1 --skip postgres_migrations_case_worker --skip postgres_migrations_case_cleanup
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_configuration -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --ignored --test-threads=1 --skip postgres_schema_manifest_case_worker --skip postgres_schema_manifest_case_cleanup
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --ignored --test-threads=1 --skip postgres_contract_case_worker
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
```

Baseline reproduction used an extracted checkout at `6c6913b8` and the current `billing_write_path_tests.rs` with only `.sql_transaction_by_name("...",` replaced by the baseline-compatible `.sql_transaction(` spelling:

```bash
cargo test --manifest-path rust/Cargo.toml --lib settlement_ignores_missing_released_settled_and_expired_splits -- --test-threads=1
```

### Results

- Formatting, strict Clippy in both profiles, and the no-default check and Clippy: exit 0.
- Isolated serial workspace suite: 137 test binaries; 2,202 passed, 0 failed, 49 ignored. The ignored set includes 45 PostgreSQL-URL-gated tests and four intentional manual/subprocess tests.
- Focused default runs: `db::domains::billing_write_path_tests::` 9 passed; `server_payments` 7 passed; `on_prem_budgets` 43 passed; `on_prem_global_budgets` 19 passed; `persistence_contract` 11 passed and 2 ignored.
- Selected PostgreSQL runs: `postgres_migrations` 7 passed and 3 filtered; `schema_manifest_postgres` 2 passed and 2 filtered; `postgres_configuration` 3 passed; `postgres_concurrency` 11 passed and 1 filtered; `persistence_contract` 1 passed and 12 filtered; full ignored `multi_instance` 14 passed and 0 failed. `postgres_migrations` includes both the SQLite v89 and generated PostgreSQL v90 migration inventory/parity checks.
- Baseline reproduction: `settlement_ignores_missing_released_settled_and_expired_splits` failed on the extracted `6c6913b8` tree with 0 passed, 1 failed, 670 filtered; the panic was an assertion failure at `rust/src/db/domains/billing_write_path_tests.rs:1051`. The same test passes on the corrective tree.
- Schema authority: `scripts/generate_postgres_schema.py --check` passed; schema manifest, SQLite checksum ledger, PostgreSQL checksum ledger, migration-count/parity tests, and `schema_manifest_postgres` all agree on v89 and the paired `0089`/`090` migration. Applied `0075`, `0076`, `087`, `088`, and `089` files and checksum entries were not modified.
- Tooling and docs: `ruff format --check` reported 125 files already formatted; `ruff check` passed; `pyright scripts/` reported 0 errors; `validate_release_docs.py` passed over 7 documents; the full tooling suite passed 638 tests with 1 skipped; the closure-citation guard covers this record after the planning update; `git diff --check` exited 0.
- Environment scope: PostgreSQL evidence is from the selected disposable local runs only; no hosted-CI or representative-Linux hardware result is claimed.

## 5. Invariant review

- A released, settled, missing, or expired split returns no `UsageOutcome`, writes no ledger posting, and changes no split state. A conflict after the guard rolls back every posting in the transaction. Active split settlement keeps the snapshotted plan/prepaid split, spend order, durable shortfall, and prepaid non-negative floor; `release_split` releases only an active split without posting. Concurrent settle/release has exactly one winner and no loser-side money movement.
- Every ledger replay identity is scoped by account with `source_kind`, `source_id`, `bucket`, and `kind`; every plan-period rail reference is scoped by account. Every replay lookup and post-conflict recheck includes the account scope. A same-account/same-purpose/same-amount replay is a no-op; a different amount is a conflict; another account with the same reference is independent; top-up and plan grant remain distinct purposes within one account.
- One database clock instant is used per settlement or active-hold result. All active-hold sums and concurrency counts exclude expired reservations using that explicit bound; no node-local clock, repeated `datetime('now')`, or SQLite-only expression decides expiry. M013 remains the only UTC helper owner.
- SQLite keeps its one connection, serialized gate, one worker, WAL/NORMAL, single-gate ownership, and immutable v1–v88 migration history plus the new append-only v89 migration. PostgreSQL keeps its frozen `087` baseline, `088` coordination migration, `089` event-code migration, and new generated `090`; no SQL transpiler, dual write, data conversion, downgrade, or backend fallback is introduced.
- No public request/response shape, status code, payment route, schema manifest version outside v89, configuration leaf, dependency, or runtime/transport ceiling changed. The settlement transaction or row lock never spans provider, stream, or file I/O. Strict Clippy remains `-D warnings`; Rust tests run serially with `--test-threads=1` and synchronize on database rows or barriers, never fixed sleeps.

## 6. Failure and recovery review

- Settlement checks the active/unexpired split under the account lock and row-lock clause, then posts and conditionally updates in one transaction. If the update changes zero rows, every posting and update rolls back. A cancelled settlement rolls back; a retry after commit sees the settled split and returns no outcome without posting again.
- A released or expired split cannot be settled. The cleanup release path can still transition an active expired split to released without money movement. Settle and release racing on the same active split serialize on the lock and row guard; exactly one state transition wins and the loser leaves no posting.
- A replay lookup is per account and purpose. A duplicate after commit is a no-op; a conflicting amount is refused before a posting, period, or audit change; a database failure rolls back. Restart observes the same durable unique indexes and replay result. No lease or cache stands in for the unique index.
- An expired hold is excluded from active sums and concurrency using one database UTC bound. A database-clock read failure aborts the operation instead of falling back to node time. Existing active-hold shortfall durability remains unchanged.
- SQLite failures keep the single gate and transaction semantics; PostgreSQL failures keep the existing pool and cancellation rollback ownership. Tests use independent connections/barriers and bounded timeouts, never fixed sleeps. No transaction is held across I/O.

## 7. Migration and compatibility review

This is a paired append-only schema change under ADR-0042. SQLite adds exactly one migration after the immutable `0088_security_event_payment_codes.sql`; PostgreSQL adds exactly one generated migration after the immutable `089` event-code migration. The frozen PostgreSQL `087` baseline and `088` coordination migration remain byte-identical, as do every existing entry in both checksum ledgers. The manifest advances to v89; the generated schema/checksum check passes. No data conversion, table rebuild, downgrade, dual write, or backend fallback occurs.

Existing request, payment, plan, budget, and settlement APIs keep their shapes and status semantics. The database-visible changes are that replay keys are account-scoped and that settlement requires an active unexpired hold. A previously global operator reference used by two accounts now has one operation per account; within one account, purpose remains distinct. A released or expired split that was previously erroneously settleable now returns no outcome and remains untouched. No public payment route, operator billing procedure, or charging policy for post-expiry usage was added.

## 8. Security review

- No new payment route, public response field, cardholder-data path, credential, token, or privilege was added. Account-scoped replay prevents one account's operator reference from colliding with or replaying another account's grant; purpose separation keeps top-up and plan grant distinct.
- Settlement and replay failures remain typed and bounded; no raw SQL, database URL, credential, or secret enters an error, log, diagnostic, plan, test fixture, or closure record. Tests use synthetic accounts and disposable local PostgreSQL databases.
- Released and expired holds fail closed with no posting. The active-hold expiry predicate uses database time, not node-local time, so a node clock cannot extend or erase a hold. No lease or cache decides money.
- The migration changes only two unique-index definitions to include `account_id`; it adds no table, column, grant, trigger, or data-copy path, and it does not rewrite applied migration or checksum history. No secret or raw body is stored in the new schema.
- Public disclosure, authorization, CSRF, admin fences, and payment status semantics remain unchanged.

## 9. Documentation and operations

- `docs/payment-boundary.md` states that replay/idempotency scope is account plus purpose, that the same reference on another account or for another purpose is independent, and that released or expired reservations are not settled.
- `architecture/deep-dive-billing.md` records the active-state/expiry settlement guard, account-scoped replay keys, and active-hold expiry semantics while preserving the transaction/shortfall boundary.
- `architecture/deep-dive-database.md` records schema v89 and the paired `0089`/`090` migration/index scope; M016 preserves these facts in its broader persistence-facade correction.
- `plans/subsystems/public-production-roadmap.md` and `plans/registry.md` mark M015 implemented and closed through this record and record the v89 schema head. Operators apply the append-only migration through the normal startup/migration owner; no manual SQL or data rewrite is required.
- Tests and tooling cover the new migration inventory, checksum ledger, generator parity, replay scope, settlement guard, and active-hold expiry; no fixed sleep or secret enters the evidence.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The baseline reproduction needed the current billing-write-path test's named-transaction helper spelling replaced with the baseline-compatible `sql_transaction` spelling so the test could compile at `6c6913b8`. | The exact current test file is not directly compilable against the baseline API, although the adapted regression still exercises the pre-fix settlement defect and fails at the guarded assertion. | Keep the API-adaptation note in Section 4; no production change is required and the corrective-tree test remains the permanent regression. |
| low | The hosted GitHub Actions workflow was not executed in this local session; PostgreSQL evidence comes from disposable local PostgreSQL 17.12 runs. | A hosted-runner-specific failure in migration inventory, checksum, or concurrency selection would not be observed locally. | Run the workflow on a hosted PostgreSQL runner when available; the local selected runs and schema-generation check remain the evidence for this closure. |

No critical, high, or medium finding is open. The historical M012 closure and immutable migration files remain unchanged; M009's qualification remains blocked under its own milestone.

## 11. Roadmap disposition

Milestone closed. The paired SQLite `0089` / PostgreSQL `090` migration and v89 schema head are in place; public-production M016 observes the v89 head and retains its own documentation and ignored-count correction. Public-production M009 remains blocked on representative Linux hardware and PostgreSQL service evidence; public-production M017 remains blocked on `routing-policy-capacity` M003 closure.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/implementation/public-production/015-financial-atomicity-replay-and-hold-expiry-corrective.md` status `ready` → `implemented`.
- `plans/subsystems/public-production-roadmap.md` section 12 row `public-production M015` status `closed` with this record linked.
- `plans/registry.md` Public production active row, dependency-ready row, and recently-closed table record M015 implemented and closed through `plans/closure/public-production/015-status.md`, including the v89 schema head.
- `tests/tooling/test_closure_record_citations.py` includes this record so the shape, citation, vocabulary, unresolved-finding, and open-corrective-plan checks cover it.
