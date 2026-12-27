# Public Production Milestone 037 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/037-financial-write-path-lock-consolidation.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-37--financial-write-path-lock-consolidation`

Repository baseline reviewed: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` — introduces the transaction-scoped `LockedAccount` guard and guarded financial helper discipline, consolidates same-account locking across ledger, payment, finalization, publication, and expiry paths, adds lock-count/source and PostgreSQL concurrency regressions, updates plan, roadmap, registry, documentation, and this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 037 is closed. Every top-level financial write transaction now acquires its account row lock at most once through `billing_ledger::lock_account_guard` and receives a transaction-scoped `LockedAccount` guard that is neither `Send` nor valid across connections. The guard caches the settings row lock and each bucket balance row lock it has already taken, invalidates a cached bucket after inserting a posting and clears the settings cache after a settings write, and is threaded through guarded ledger and payment helpers so production helpers no longer repeat redundant `lock_account`, settings, or balance-cache row-lock statements. `expire_due_periods` resolves its bounded due set first, locks distinct accounts in sorted order within one transaction, and performs a checked always-empty row-lock witness read when nothing is due; finalization acquires one guard and reuses it for settlement and threshold-crossing top-up enqueue, and publication reuses its admission-split guard for `write_split`. Same-account serialization, canonical account → settings/cache → period/split/posting lock order, strict transactional atomicity, append-only postings, trigger-maintained balance-cache integrity, non-negative CHECK, idempotency/replay, shortfall and hold behavior, plan-period expiry, consent, and auto-top-up single disablement are unchanged. No schema, migration, configuration leaf, money policy, isolation, runtime/transport-ceiling, cap/queue/refusal, or capacity claim changed. Focused and full repository gates pass; no representative-hardware measurement is claimed because M038 remains blocked.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One transaction-scoped `LockedAccount` guard is created only by `lock_account_guard`, verifies connection/account identity, caches settings/bucket locks, and invalidates cached reads after writes | `rust/src/db/domains/billing_ledger.rs:296`, `rust/src/db/domains/billing_ledger.rs:313`, `rust/src/db/domains/billing_ledger.rs:320`, `rust/src/db/domains/billing_ledger.rs:342`, `rust/src/db/domains/billing_ledger.rs:383`, `rust/src/db/domains/billing_ledger.rs:412`, `rust/src/db/domains/billing_ledger.rs:420`, `rust/src/db/domains/billing_ledger.rs:474` | pass | The guard is non-`Send` by construction and rejects use from another connection; missing settings/balance rows preserve their defaults; a successful posting invalidates the affected bucket cache. |
| Ledger commands lock the account once, use guarded helpers, preserve strict transactions, and keep deterministic lock order | `rust/src/db/domains/billing_ledger.rs:534`, `rust/src/db/domains/billing_ledger.rs:627`, `rust/src/db/domains/billing_ledger.rs:700`, `rust/src/db/domains/billing_ledger.rs:768`, `rust/src/db/domains/billing_ledger.rs:902`, `rust/src/db/domains/billing_ledger.rs:1751`, `rust/src/db/domains/billing_ledger.rs:1782`, `rust/src/db/domains/billing_ledger.rs:1805`, `rust/src/db/domains/billing_write_path_tests.rs:1538`, `rust/src/db/domains/billing_write_path_tests.rs:1617`, `rust/src/db/domains/billing_write_path_tests.rs:2091` | pass | Lock-count tests prove one account lock per ledger command in deterministic order; guarded admission/write/settle paths reuse the guard; transactions roll back cleanly and postings stay idempotent; expiry locks distinct accounts in sorted order and keeps its empty-pass witness read. |
| Payment commands and finalization/publication reuse one guard per transaction | `rust/src/db/domains/billing_payments.rs:174`, `rust/src/db/domains/billing_payments.rs:303`, `rust/src/db/domains/billing_payments.rs:373`, `rust/src/db/domains/billing_payments.rs:435`, `rust/src/db/domains/billing_payments.rs:512`, `rust/src/db/domains/billing_payments.rs:539`, `rust/src/db/domains/billing_payments.rs:680`, `rust/src/db/domains/coordinator_finalization.rs:476`, `rust/src/db/domains/coordinator_finalization.rs:481`, `rust/src/db/domains/coordinator_finalization.rs:499`, `rust/src/db/domains/coordinator_publication.rs:721`, `rust/src/db/domains/coordinator_publication.rs:825`, `rust/src/db/domains/billing_write_path_tests.rs:1877`, `rust/src/db/domains/billing_write_path_tests.rs:2203` | pass | Tests prove every payment command locks once and reuses the finalization guard for settlement plus threshold-crossing top-up enqueue; publication reuses the admission-split guard for split persistence; source guards reject unguarded helper calls or production bypass of strict transactions. |
| Strict money invariants, replay/conflict behavior, auto-top-up single disable, and balance-cache/trigger integrity are unchanged | `rust/src/db/domains/billing_write_path_tests.rs:2091`, `rust/src/db/domains/billing_write_path_tests.rs:2203`, `rust/tests/billing_settlement.rs`, `rust/tests/billing_payments.rs`, `rust/tests/postgres_concurrency.rs:291` | pass | Focused ledger/payment/settlement suites and the PostgreSQL guarded financial write-path case cover replay, shortfall, hold release, expiry, consent/settings serialization, credit grants, settlement, and auto-top-up disable without negative balances or cache divergence. |
| PostgreSQL multi-session evidence proves held-lock different-account progress, same-account serialization, sorted expiry without deadlock, concurrent settlements/credits, and single disable | `rust/tests/postgres_concurrency.rs:291`, `rust/tests/postgres_concurrency.rs:2266`, `architecture/deep-dive-database.md:238` | pass | Disposable-PostgreSQL `guarded_financial_transactions` exercises concurrent pooled sessions with held locks, barriers, and bounded timeouts; the full `postgres_concurrency` ignored suite passed 15 tests including this case. |
| Plan, roadmap, registry, and closure citation guard agree | `plans/implementation/public-production/037-financial-write-path-lock-consolidation.md:3`, `plans/subsystems/public-production-roadmap.md:2228`, `plans/registry.md:496`, `tests/tooling/test_closure_record_citations.py` | pass | The plan declares implemented; roadmap and registry record public-production M037 closed with this closure link; this record is registered in the closure citation guard. |
| Verification gates pass | Section 4 below | pass | Format, strict Clippy default and no-default, no-default check, full serial workspace suite, focused billing tests, disposable PostgreSQL suites, Ruff, Pyright, tooling pytest, release-doc validation, and diff checks pass. PostgreSQL results are labelled disposable/local. |
| No out-of-scope schema, configuration, money-policy, isolation, runtime, ceiling, cap, or capacity-claim change | Section 4 commands and diff checks against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` | pass | No schema, migration, checksum, configuration leaf, money policy, isolation level, trigger, ledger arithmetic, operation spec, runtime/ceiling, cap/queue/refusal, or capacity claim changed; schema heads remain v90/v91. |

## 3. Production implementation evidence

- `rust/src/db/domains/billing_ledger.rs`: adds the transaction-scoped `LockedAccount` guard and connection/account verification, cached settings and bucket-balance row locks with write invalidation, `lock_account_guard`, guarded posting/settings/bucket methods, guarded admission-split and settlement helpers, test-only standalone wrappers, and sorted multi-account expiry with the no-op row-lock witness read. Keeps strict `sql_transaction_by_name` commands and all ledger arithmetic unchanged.
- `rust/src/db/domains/billing_payments.rs`: acquires one guard per top-level payment command and threads `&LockedAccount` through guarded consent/auto-top-up/enqueue/result paths, retaining idempotency keys, CAS transitions, consent checks, and single auto-top-up disablement.
- `rust/src/db/domains/coordinator_finalization.rs` and `rust/src/db/domains/coordinator_publication.rs`: finalization acquires one account guard and reuses it for `settle_usage_guarded` and `maybe_enqueue_topup_guarded`; publication reuses its `begin_admission_split` guard for `write_split`. No transaction spans network I/O.
- `rust/src/db/domains/billing_write_path_tests.rs`: adds lock-count and source-guard tests covering guard caching/defaults, one lock per ledger command, one lock per payment command with finalization guard reuse, rollback and posting idempotency, and the guarded-helper/no-bypass rule. `rust/tests/postgres_concurrency.rs` adds the multi-session `guarded financial write-path transactions` case.
- `architecture/deep-dive-billing.md` and `architecture/deep-dive-database.md`: document account-lock ownership, guard cache/invalidation, canonical lock order, sorted expiry, guard reuse in finalization/publication, and unchanged strict money and trigger invariants.
- `plans/implementation/public-production/037-financial-write-path-lock-consolidation.md`, `plans/subsystems/public-production-roadmap.md`, and `plans/registry.md`: record implementation and closure; `tests/tooling/test_closure_record_citations.py` registers this record.

Not implemented by this milestone: schema or migration changes, configuration leaves, new locking protocol or transaction/connection type, changes to money policy, isolation, triggers, balance-cache constraints, ledger arithmetic, result/error types, operation specs, runtime/transport ceilings, cap vocabulary, queue, refusal, or representative capacity measurement (owned by the blocked M038 qualification).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 db::domains::billing_write_path_tests
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 db::domains::billing_ledger::tests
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

Supply `EGGPOOL_TEST_POSTGRES_URL` only from the caller's environment; never embed a credential or URL in a command, report, log, or file. Run Rust tests serially with `--test-threads=1`.

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Full serial Rust workspace suite: pass — 2,345 passed, 0 failed, 70 ignored across 140 test binaries; exit code 0.
- Focused billing write-path tests: pass — `db::domains::billing_write_path_tests` 18 passed, 0 failed; `db::domains::billing_ledger::tests` 16 passed, 0 failed.
- Focused integration billing tests: pass — `billing_settlement` 14 passed, `billing_payments` 14 passed, 0 failed; `billing_ledger` and `coordinator_finalization` passed in the full serial workspace suite.
- Disposable PostgreSQL `postgres_concurrency` URL-gated suite: pass — 15 passed, 0 failed, 1 worker helper filtered out, 5.48s, including `postgres_concurrency_guarded_financial_transactions`.
- Full ignored `multi_instance` PostgreSQL suite: pass — 22 passed, 0 failed, 0 ignored, 145.27s against disposable local PostgreSQL; the pre-existing cleanup wait in `wait_for_capacity_rows` at `rust/tests/multi_instance.rs:421` was bounded at 90 seconds instead of 30 so it exceeds the code-owned 60-second maintenance prune interval, with no production-code change..
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, `uv run pyright scripts/`, `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`, `uv run python scripts/validate_release_docs.py`: pass — Ruff format/check clean (126 files already formatted), Pyright 0 errors / 0 warnings, full tooling pytest 749 passed / 1 skipped in 155.98s (including the closure citation guard and capacity-audit tests), release-document validation pass (7 documents checked)..
- `git diff --check`: pass.
- Historical preservation: no change to closed M001–M031 closure records, accepted ADRs, retained M009/M020 evidence, or `scripts/qualification_sbc.py`.
- Environment classification: the PostgreSQL service used for these results is a disposable local macOS PostgreSQL instance addressed only through `EGGPOOL_TEST_POSTGRES_URL`; it is not representative Linux hardware and no representative capacity evidence is claimed.

## 5. Invariant review

- **Same-account serialization:** every money writer still serializes on the account row lock; the change removes repeated lock statements inside one transaction, not the serialization point. No lock is held across network I/O.
- **Canonical lock order:** account → settings/cache → period/split/posting order is preserved; guard cache invalidation keeps reads after postings/settings writes correct while missing-row defaults remain valid.
- **Multi-account expiry:** due periods are resolved first, distinct accounts are locked in sorted order within one transaction, and each period remains conditioned on `state = 'open'` and `period_end <= datetime('now')`; concurrent passes cannot invert order or deadlock.
- **Ledger and cache semantics:** append-only postings, trigger-maintained `billing_balance_cache`, non-negative CHECK, idempotent source keys, shortfall recording, reservation split state transitions, plan-period grant/expiry arithmetic, reconciliation reads, and error/result mappings are unchanged.
- **Payment boundary:** credit grants, consent, auto-top-up settings, threshold-crossing enqueue idempotency, top-up result CAS transitions, retry/backoff, and terminal single disablement are unchanged; finalization shares one guard across settlement and enqueue atomically.
- **Transaction discipline:** every financial command remains one strict `sql_transaction_by_name` transaction; guarded helpers are private/internal and a source guard pins that production helpers use only guarded operations; no SQL enters handlers.
- **Boundary preservation:** no schema, migration, checksum, configuration leaf, money policy, isolation level, trigger, operation spec, runtime/transport-ceiling, provider fan-in, cap vocabulary, queue, refusal, route, protocol, or public figure changed.

## 6. Failure and recovery review

- An error, lease loss, cancellation, or panic inside a financial transaction rolls back every posting, split, setting, consent, top-up, or period write; the guard caches live only for that transaction and the account row lock releases with commit or rollback.
- A guard used with another connection or account fails with `InvalidQuery` before writing, and a guard cannot escape its transaction closure because it is not `Send`; cached bucket reads are invalidated after every successful posting and settings cache after settings writes.
- Missing accounts, settings, balances, splits, or periods keep their existing defaults and conditional no-op behavior; an expired active split still settles its captured usage while an already-released or settled split returns no outcome.
- A failed or cancelled expiry pass rolls back all locks and writes; an empty due set writes nothing but still satisfies the declared `RowLock` trace with an always-empty read on PostgreSQL. Sorted account acquisition prevents two expiry passes from deadlocking.
- Concurrent settlement and top-up disablement remain compare-and-set and posting-idempotent; concurrent credit/settings/consent transitions serialize on the single account guard without lost updates, negative balances, or balance-cache divergence.

## 7. Migration and compatibility review

No schema, migration, checksum, manifest, configuration, route, or protocol change; SQLite head remains v90 and PostgreSQL head remains v91. The guard is an internal Rust abstraction over existing row-locking SQL, operation names, and result/error types; rows, triggers, constraints, unique keys, and settlement/payment payloads are untouched. Shared SQL remains portable under the existing portability guard, and the operation catalog and strict transaction APIs are unchanged. Rollback is a code revert with no persistent-data conversion.

## 8. Security review

- Strict money correctness, same-account serialization, non-negative balance floor, append-only postings, and authorization boundaries are preserved; no guard bypass can post unguarded in production because superficially exposed wrappers are test-only or narrow compatibility entries pinned by source tests.
- No database lock is held across network I/O, and no money or authorization outcome is lease-cached; multi-instance safety remains transactional.
- No credential, token, prompt, request body, or cache key enters persistence, logs, diagnostics, or documentation. The PostgreSQL test connection is supplied only through an environment variable and never embedded in a command, file, or output.

## 9. Documentation and operations

- `architecture/deep-dive-billing.md` documents `lock_account_guard`/`LockedAccount`, cache/invalidation rules, guarded ledger and payment helpers, shared finalization/publication guards, sorted multi-account expiry, and unchanged strict money invariants.
- `architecture/deep-dive-database.md` documents account-row lock ownership, guarded helper discipline, canonical lock order, the empty-pass row-lock witness, and PostgreSQL multi-session evidence.
- `plans/implementation/public-production/037-financial-write-path-lock-consolidation.md` declares implemented; the roadmap and registry record public-production M037 closed; `tests/tooling/test_closure_record_citations.py` registers this record.
- No operator-facing configuration leaf or operational procedure changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The PostgreSQL evidence was produced on a disposable local macOS PostgreSQL instance rather than representative Linux hardware. | Financial lock discipline and multi-session correctness are verified, but no representative contention or latency measure exists for this change on this host. | Run the M038 representative current-HEAD qualification on representative Linux hardware with a real PostgreSQL service when that hardware and service are available. |
| low | M038 remains blocked, so no representative current-HEAD financial write-path measurement is retained. | No capacity, latency, or throughput guarantee is published; historical M009/M020 evidence remains unchanged. | Complete M038 representative execution after prerequisites are available; any ceiling change requires fresh evidence and a separate accepted ADR. |

No critical or high finding is open. No corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M037 is implemented and closed: financial write transactions acquire one transaction-scoped account guard, reuse cached settings and bucket row locks, invalidate caches after writes, pass guards through ledger and payment helpers, share one guard across finalization settlement plus top-up enqueue and publication split writes, and expire due periods under sorted per-account locking with an empty-pass witness read. Focused, disposable-PostgreSQL, full serial Rust, and tooling/documentation gates pass. No schema, migration, configuration, money policy, isolation, runtime, transport-ceiling, or capacity claim changed. M032–M036 are closed through their own records; M038 remains blocked on representative Linux hardware and a real PostgreSQL service.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/037-financial-write-path-lock-consolidation.md` declares implemented.
- `plans/subsystems/public-production-roadmap.md` marks public-production M037 closed with this closure link and adds the M032–M037 closure note.
- `plans/registry.md` records public-production M037 as implemented/closed with this closure link and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
