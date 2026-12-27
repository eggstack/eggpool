# Public Production Milestone 37 — Financial write-path lock consolidation

Status: implemented

Repository baseline: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-37--financial-write-path-lock-consolidation`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep explicit storage topology, fail-closed public gates, and truthful settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — remove redundant lock statements without weakening money correctness or claiming capacity.
- `plans/001-terminology-and-domain-model.md` — keep account, bucket, ledger posting, settlement, reservation split, allowance, prepaid, top-up, and reconciliation vocabulary unchanged.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement evidence remains authoritative.
- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` — prepaid balance, plan allowance, shortfall, and operator payment boundary remain authoritative.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — typed persistence, portable shared SQL, and strict transactional commands.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — strict money state is transactional, never lease-cached; multi-instance safety covers concurrent PostgreSQL sessions.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime, transport-ceiling, or capacity-claim change.

Primary class: infrastructure

## 1. Objective

Introduce an explicit internal lock-acquisition discipline for financial write transactions so each top-level transaction locks the account row once and helpers operating under that lock do not repeat redundant `lock_account`, settings, or balance-cache row-lock statements. Preserve same-account serialization where money correctness requires it, canonical lock ordering, strict transactional atomicity, idempotency/replay, hold/shortfall behavior, plan-period expiry, auto-top-up single disablement, trigger-maintained balance-cache integrity, and all result types. No schema, migration, configuration leaf, money-policy, or isolation change.

## 2. Why this milestone is ready

The strict ledger/payment/settlement/budget owners, PostgreSQL persistence backend, lock-ordering fixes, crash reconciliation, v88/v89/v90 schema head, and financial write-path contract tests are implemented and closed through `public-production` M004, M006, M007, M013–M015, M018, M020–M023, M028, M029, and M031. `billing_ledger.rs`, `billing_payments.rs`, and `billing_write_path_tests.rs` already encode the authoritative transaction invariants and operation specs.

This milestone has no hard dependency beyond those closed milestones and accepted ADRs. It has no interface dependency on other capacity plans: M035 only reads ledger/balance cache after this plan's read-side remains unchanged, and M038 measures concurrency after closure. Existing SQLite/PostgreSQL transaction tests and concurrency fixtures provide deterministic evidence; no schema, config, or external service is required. Disposable PostgreSQL is needed for multi-session contention tests.

## 3. Current implementation evidence

- `rust/src/db/domains/billing_ledger.rs::lock_account` executes a row-lock select on `users` for the account; `lock_account_settings` row-locks `billing_account_settings`; `bucket_balance` calls `lock_account` again before row-locking `billing_balance_cache`. `insert_posting` calls `lock_account` then `bucket_balance` (which calls `lock_account` again), so one posting acquires the account row lock twice and locks the cache row.
- `billing_ledger.rs::admission_split` locks the account, then locks settings and calls `bucket_balance` for plan allowance and prepaid (each re-locking the account); `write_split` locks account/settings and both bucket balances again; `settle_usage` locks the account then calls `bucket_balance` multiple times and `insert_posting`, which re-locks the account and cache rows; `expire_due_periods` loops due periods and per period locks the account, then calls `bucket_balance` and `insert_posting` with further duplicate account/cache locks.
- `rust/src/db/domains/billing_payments.rs` top-level commands (`apply_credit_grant`, consent/auto-topup setters, top-up result recording, enqueue paths) also acquire account/settings/bucket locks through ledger helpers, often repeating the same account lock inside one transaction. Operation specs declare row-lock/unique-constraint contracts (for example `SetAutoTopup`, `RecordTopupResult`, `ApplyCreditGrant`).
- The same-account serialization is intentional: all money writers must serialize against one another so holds, debits, credits, plan expiry, shortfalls, and auto-top-up triggers cannot race or create negative balances. The redundant work is repeated lock statements inside one transaction, not the serialization point itself. `billing_balance_cache` is trigger-maintained from append-only postings with a non-negative CHECK; `reconciliation` only reports deltas and repairs nothing.
- `rust/src/db/domains/billing_write_path_tests.rs`, `rust/tests/billing_ledger.rs`, `rust/tests/billing_payments.rs`, `rust/tests/billing_settlement.rs`, `rust/tests/coordinator_finalization.rs`, `rust/tests/postgres_concurrency.rs`, and `rust/tests/multi_instance.rs` cover ledger math, idempotent posting, holds/shortfall, grants/consent/top-up, settlement/auto-top-up, crash recovery, and shared concurrency. No test currently pins one account lock statement per top-level financial transaction or detects redundant helper lock acquisitions.
- No PostgreSQL statement-level or schema change is needed; `sql::Connection` row-lock clauses already map to SQLite/PostgreSQL semantics, and all financial writes run inside existing strict transactions. Historical M009 evidence did not isolate write-path lock statement counts.

## 4. Invariants that must not regress

- Strict financial correctness stays primary: same-account writers serialize through the account row lock first; no lost update, double posting, double credit/grant, negative balance, cache divergence, negative hold, duplicate top-up, double auto-top-up disable, or lost settlement is introduced.
- Every financial write remains one existing strict transactional command with unchanged isolation/transaction boundaries and error mapping. A guard/token must prove the lock is held; helpers must not silently bypass locking or make a financial write outside the transaction.
- Canonical lock order is preserved (account before settings/cache/period/split/posting rows; existing multi-row ordering remains deterministic), and no new lock direction/deadlock is introduced. For multi-account transactions (for example due-period expiry), the selected due set and atomic transaction scope are preserved; account lock acquisition must be deterministic and each account locked at most once per transaction.
- Ledger posting uniqueness/idempotency (`ON CONFLICT` / source key semantics), balance-cache trigger behavior/non-negative CHECK, plan-period expiry idempotency, frozen rail-reference replay, shortfall recording, active-hold expiry, settlement/auto-top-up CAS, and payment replay rules remain unchanged.
- SQLite keeps one connection/gate/worker and unchanged local behavior; PostgreSQL keeps SQL portability and shared multi-instance correctness. No SQL moves into handlers; no new SQL dialect or driver import enters domain modules.
- No schema, migration, checksum, configuration leaf, route, protocol, money policy, dependency, runtime/ceiling, cap/queue/refusal, or capacity-claim change. The `routing-policy-capacity` M003 cap vocabulary, `providers/client_pool.rs`, and `routing.inflight_penalty` remain untouched. Historical closures/evidence remain immutable.
- SQL queries that read balance/cache under the guard must not skip the account serialization point, and account existence/unknown-account behavior must remain exactly as today (missing account no-ops/errors per existing operation spec).

## 5. Scope

### In scope

- Introduce private financial transaction lock-discipline helpers (a locked-account guard/token or equivalent reviewed abstraction) in `rust/src/db/domains/billing_ledger.rs` or a private child module; acquire the account lock once at each top-level financial transaction entry, let guarded helpers reuse the proof, and eliminate repeated account/settings/bucket row-lock statements inside one transaction.
- Convert all production financial write paths in `billing_ledger.rs`, `billing_payments.rs` (and any direct guarded callers in billing domains) to the discipline while preserving result types, errors, idempotency, and operation specs.
- Keep safe lock-acquiring wrapper behavior for standalone/test callers so no helper can accidentally run unguarded, and ensure any signature changes are internal `pub(crate)` only.
- Add statement/lock-count instrumentation or a test seam proving one account lock per top-level transaction and no duplicate account/cache lock loops, plus concurrency tests for same/different accounts, idempotency, expiry, auto-top-up, and recovery.
- Update billing/database architecture docs explaining ownership of the account lock and guarded helper discipline.

### Explicitly out of scope

- No schema/migration/trigger/index change, no new table/column, no change to ledger posting arithmetic, pricing, plan terms, settlement, or payment protocol.
- No removal of same-account serialization and no lease/cache-based money decision; no optimistic concurrency rewrite or transaction isolation change.
- No new lock kind, queue, retry policy, refusal, configuration leaf, runtime/ceiling, API route/field, or capacity claim.
- No change to read-side admin/reconciliation/M035 summary paths except compatibility of internal helper calls if needed.
- No external payment integration or live operator billing run.

## 6. Required production changes

- **Guarded lock discipline:** in `rust/src/db/domains/billing_ledger.rs` (or private child module), define a private guard/token that borrows the SQL connection or is created by a `lock_account_guard(connection, account_id)` entry point. Guard creation acquires the account row lock once (existing `lock_account` SQL semantics), records whether the account exists, and exposes guarded operations for settings lock/read, bucket balance read/lock, posting insert, split/admission/settlement helpers, and plan-period operations. Guarded helpers must not call `lock_account` again or re-issue duplicate row-lock statements for the same account/settings/cache rows; cache or track per-guard settings/bucket access as appropriate while preserving missing-row defaults and row-lock semantics needed for correctness. All financial writers for an account must still acquire the account lock first; if a cache row lock is retained, acquire each bucket row at most once per guarded transaction. Provide a documented standalone wrapper only where an existing external/test caller begins its own transaction and needs the lock; production top-level paths must acquire once.
- **Convert ledger paths:** update `insert_posting` to a guarded posting helper (with a compatibility wrapper for standalone test callers that acquires a guard once) and convert `admission_split`, `write_split`, `settle_usage`, plan-period open/adjustment/expiry, and any other `billing_ledger.rs` financial command to lock the account once and pass the guard through all helpers. Preserve exact idempotent posting behavior, trigger/cache checks, non-negative balance guards, shortfall/split semantics, and error mapping. `expire_due_periods` must preserve the selected due set/atomic transaction and lock each distinct account at most once (using a per-transaction guard map/explicit ordering if multiple accounts are touched) without changing which periods expire.
- **Convert payment paths:** update `rust/src/db/domains/billing_payments.rs` commands (`apply_credit_grant`, consent/auto-topup setters, enqueue/result recording, any settings/replay path) to acquire one guard per account transaction and reuse it through settings/ledger/bucket operations; preserve unique-constraint replay ordering (changed-amount conflict before writes), audit insertion, top-up CAS, and terminal auto-top-up disable atomicity. Guarded helpers must not hold a lock across network I/O or span multiple transactions; no network I/O exists in these paths.
- **Tests/guards:** add a test-only statement/lock counter or trace seam and tests asserting each top-level transaction path issues exactly one account row lock (`lock_account`/users row lock), avoids duplicate account/settings/bucket lock statements inside the same guard, and acquires no lock outside the guard. Add PostgreSQL concurrent tests for same-account settlements/credit grants/top-ups/consents/plan-expiry (serialization and invariants) and different accounts (progress without cross-account serialization), replay/idempotence, no negative balance, no duplicate auto-topup disable, no ledger/cache divergence, and no deadlock under deterministic barrier ordering. Add a source guard that financial helpers cannot silently call the unguarded account-lock path inside an already guarded transaction (private visibility/compile-time proof plus focused scan).
- **Documentation:** update `architecture/deep-dive-billing.md` and `architecture/deep-dive-database.md` for the account-lock ownership model, guarded helper rules, canonical ordering, and unchanged strict financial/trigger semantics.

## 7. Ordered work packages

### Work package A — Guard primitive and lock-count test seam

Intent: make “account locked once per transaction” a compile-time/structural rule rather than an incidental convention.

Required changes: add private guard/token and guarded read/settings/bucket/posting helpers in `billing_ledger.rs`; preserve standalone lock-acquiring wrappers with narrow visibility; add test-only lock statement count seam.

Acceptance evidence: unit tests prove guard creation locks once, guarded helper calls issue no duplicate account lock, missing account/default balance behavior matches, and helper visibility prevents using guarded internals without the correct entry point.

### Work package B — Ledger and plan-period write paths

Intent: remove redundant locks from posting, admission, split, settlement, adjustment, and expiry paths without changing money results.

Required changes: convert `insert_posting` call sites and all ledger/plan-period commands to the guard; preserve due-set/transaction scope and idempotency; keep trigger/cache checks and shortfall rules.

Acceptance evidence: existing ledger/math/idempotency/hold/shortfall tests pass; lock-count tests show one account lock per top-level ledger/expiry transaction; concurrent same-account tests serialize correctly; different accounts proceed; expiry due set/results identical.

### Work package C — Payment and top-up write paths

Intent: consolidate payment/consent/auto-topup/credit/top-up-result locks while preserving replay and terminal-disable atomicity.

Required changes: convert `billing_payments.rs` commands to one guard per account transaction; preserve replay conflict ordering, audit, CAS, and auto-topup disable; keep top-up result path strict.

Acceptance evidence: payment/billing tests and new concurrent same/different-account tests preserve replay/idempotency/audit/auto-topup/credit invariants; lock-count equality holds for every converted command; no double grant/disable or cache divergence.

### Work package D — Guards, docs, and regression gates

Intent: pin the locked discipline and preserve all contracts/docs.

Required changes: add source/lock-count guards, PostgreSQL/multi-instance/barrier tests, and billing/database docs; preserve historical closures/evidence.

Acceptance evidence: focused/full default/no-default Rust, Clippy, PostgreSQL/multi-instance, tooling, release-doc where applicable, and `git diff --check` pass; no schema/config/runtime/ceiling/money-policy change exists.

## 8. Failure, cancellation, restart, contention semantics

- A guard drop does not release the account row lock; the database transaction owns locks until commit/rollback. A failed/cancelled transaction rolls back all ledger/cache/settings writes and releases locks; no partial posting or balance movement survives.
- Same-account writers still serialize at the account row lock, so concurrent settlement, credit grant, top-up result, consent, and plan expiry preserve strict balances/holds/idempotency. Different accounts do not share a lock (unless an operation explicitly spans multiple accounts, where deterministic ordering prevents deadlock); contention/lock timeout/serialization errors retain existing fail-closed busy mapping.
- A duplicate/stale snapshot remains governed by compare-and-set/unique constraints, not in-memory locks. A retried guarded helper in a new transaction must acquire a fresh guard; a cancelled future cannot reuse a dead transaction's guard.
- Trigger-maintained balance cache and non-negative CHECK remain authoritative; guard reads must see committed state after acquiring the account lock and must not skip existence checks or write outside the transaction. Crash/restart reconciliation behavior is unchanged.
- Synchronization in tests uses database row locks, barriers, and bounded timeouts, never fixed sleeps. SQLite's single gate remains unchanged; PostgreSQL multi-session tests prove the lock discipline rather than relying on SQLite serialization.

## 9. Compatibility and migration

No schema, migration, checksum, configuration leaf, persisted state, or external protocol changes. Public crate APIs, result/error enums, ledger arithmetic, settlement/payment semantics, and operation specs stay unchanged; only private/internal `pub(crate)` helper signatures and lock-call structure change. Rollback is code revert with no data conversion. SQLite local behavior is functionally identical; PostgreSQL shared SQL remains portable through the persistence contract and guards.

## 10. Required tests

- `rust/src/db/domains/billing_write_path_tests.rs`: guard creation/visibility, one account lock per guarded path, no duplicate settings/cache locks, missing account/default defaults, idempotent posting, conflict/replay ordering, and failure rollback.
- `rust/tests/billing_ledger.rs`, `billing_payments.rs`, `billing_settlement.rs`, `coordinator_finalization.rs`: existing money/settlement/auto-topup/payment tests plus guarded-path lock-count assertions and idempotence/shortfall/hold/plan-expiry coverage.
- `rust/tests/postgres_concurrency.rs` (ignored unless `EGGPOOL_TEST_POSTGRES_URL` supplies a disposable PostgreSQL database) and `rust/tests/multi_instance.rs`: concurrent same-account settlement/grant/topup/expiry serialization and different-account progress, no deadlock/lost update/negative balance/duplicate posting/auto-topup double-disable/cache divergence, and deterministic lock-order evidence.
- Source guard tests that guarded financial helpers cannot call unguarded account locking and no handler/domain code bypasses the strict transaction contract; synchronization uses observable database state and bounded timeouts, not fixed sleeps.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_finalization -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Supply `EGGPOOL_TEST_POSTGRES_URL` only from the caller's environment; never embed a credential/URL in a command, report, log, or file. Run Rust tests serially with `--test-threads=1`.

## 12. Documentation updates

- `architecture/deep-dive-billing.md` — account-lock ownership, guarded transaction helper discipline, canonical lock order, and strict money/idempotency invariants.
- `architecture/deep-dive-database.md` — row-lock scope, multi-account deterministic ordering, SQLite/PostgreSQL portability, and lock-count/transaction semantics.
- Preserve accepted ADRs, settlement/payment boundary docs, historical closures, and evidence.

## 13. Acceptance criteria

- Every top-level financial transaction path acquires the account row lock at most once and guarded helpers issue no redundant `lock_account`/settings/cache row-lock statements for the same account within that transaction; lock-count tests/guards pin this for ledger and payment paths.
- Strict same-account serialization and canonical ordering remain; no lost update, double posting/grant/credit, negative balance, cache divergence, shortfall/hold regression, plan-expiry regression, CAS/replay regression, auto-top-up double disable, or deadlock is introduced.
- Different-account operations do not serialize on an unintended shared lock; PostgreSQL multi-session evidence proves the discipline while SQLite local behavior stays unchanged.
- Public/internal behavior, result/error types, transaction boundaries/isolation, triggers/cache constraints, and operation specs remain compatible; no schema/config/runtime/ceiling/money-policy/capacity-claim change lands.
- Focused and full default/no-default Rust, Clippy, PostgreSQL/multi-instance, tooling, release-doc, and `git diff --check` gates pass with truthful environment classification.

## 14. Stop conditions

Stop and report rather than improvise if: preserving strict money correctness requires keeping repeated account locking or changing transaction boundaries/isolation/schema; a guarded helper cannot prove it runs under the account lock without weakening compile-time/source guarantees; multi-account transactions require a new locking protocol/schema; SQLite/PostgreSQL behavior diverges; a money-policy or deletion of same-account serialization appears necessary; or scope expands into M032–M036 or M038 ownership.

## 15. Closure evidence required

The later closure record must include implementation commits; work-package evidence; lock-count/source-guard test results proving one account lock per top-level transaction; ledger/payment/settlement/expiry/idempotency/auto-topup regression results; PostgreSQL multi-session same/different-account and deadlock/negative-balance/cache-divergence evidence; confirmation of unchanged public/operation contracts and no schema/config/runtime/ceiling/money-policy/capacity claim; full default/no-default Rust, Clippy, tooling, release-doc, and `git diff --check` results; truthful environment limits. No closure record is created by this plan.

## 16. Handoff notes

- Keep same-account serialization through the account row lock; the win is removing repeated lock statements inside one guarded transaction, not removing locking.
- Make guarded helpers private/compile-time constrained so a future caller cannot silently bypass the account lock or call `insert_posting` unguarded in production.
- Preserve canonical lock order and deterministic multi-account acquisition; never introduce a new lock direction or hold a database lock across network I/O.
- Do not touch triggers, ledger arithmetic, balance-cache constraints, or schema. M035 only reads these tables and must remain independent.
- Rust tests are serial; PostgreSQL tests require an environment-supplied disposable database URL; never include credentials, raw bodies, prompts, or cache keys in docs/logs/artifacts.
