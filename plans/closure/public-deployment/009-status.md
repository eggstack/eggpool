# Public Deployment Milestone 009 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/009-prepaid-allowance-ledger-and-admission-debit.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-9--prepaid-allowance-ledger-and-admission-debit`

Decision record implemented as written:

- `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md`
  decisions 1, 2, 3, 5, 6, and 7. Decision 4 is the payment boundary this
  milestone deliberately does not implement; that is milestone 10.

Repository baseline reviewed: `b6bd3889` plus the uncommitted change set in
this worktree, branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- No commit and no pull request. The whole change set is uncommitted at
  `b6bd3889`, and every command in section 4 ran locally (macOS arm64). No CI
  job ran for this change set.

## 1. Executive finding

An account now holds money as an append-only ledger, admission refuses a
request the ledger cannot fund, and a completed request is debited exactly the
split captured when it was admitted.

A balance is derived, never stored as authority:
`billing_ledger_postings` is the fact, `billing_balance_cache` is a read model
maintained by a trigger in the same transaction, and reconciliation recomputes
the cache from the postings instead of repairing it. Money enters only through
an audited grant or adjustment, a hold moves nothing, and a settled cost above
the split becomes a durable shortfall rather than a negative bucket.

The refusal is proven at the transaction boundary: with accounting enabled and
a member holding no funds, one attributed publication returns
`PublicationError::InsufficientFunds` with the configured default top-up
amount, and the rollback leaves zero request rows, zero attempt rows, zero
reservations, and zero routing decisions, with the router's claim released.
The endpoint maps that error to `402` with the machine-readable code
`insufficient_balance`, and the hint is omitted when no default is configured.

## 2. Requirement-to-evidence matrix

| Requirement (plan section 13) | Evidence | Result |
|---|---|---|
| A completed request realizes exactly the settlement amount across the two buckets, in the admission proportion, and a replay realizes nothing | `billing::write_path_tests::the_ledger_write_paths_are_idempotent_and_debit_the_snapshot_split` (plan portion 5,000,000 debited, replay answers `None`, cache equals the posting sum); `billing::write_path_tests::a_shortfall_debits_both_buckets_to_zero_and_records_the_rest` (plan 1,000,000 then prepaid 2,000,000 across one split, remainder 2,000,000); `billing_ledger::a_grant_posts_once_and_a_replayed_reference_posts_nothing` | pass |
| An unfunded request is refused with `402 insufficient_balance`, writes no request row, and consumes no provider attempt | `coordinator_publication::an_unfunded_admission_writes_no_request_and_consumes_no_attempt` (typed refusal, row counts `(0, 0, 0, 0)`, claim released); `coordinator::endpoints::insufficient_funds_refusal_tests::the_refusal_is_a_402_with_a_stable_code_and_an_optional_hint` (402, `insufficient_balance`, hint present/omitted, both error envelopes) | pass |
| With overflow disabled, an exhausted plan refuses instead of drawing prepaid | `billing::write_path_tests::overflow_disabled_refuses_even_when_prepaid_could_pay` (a member holding 5,000,000 prepaid is held at plan 0, prepaid 0, unfunded against a 5,000,000 ask; the same ask funds 0 plan and 5,000,000 prepaid once overflow is enabled); `billing::ledger::tests::overflow_off_refuses_rather_than_drawing_prepaid` (`split_hold(5,000, 1,000, 90,000, false)` takes the 1,000 plan microdollars, takes nothing from 90,000 prepaid, and reports unfunded); `billing_ledger::an_account_with_no_position_reads_zeroes_and_owns_its_overflow_toggle` (the setting is per account and defaults to enabled) | pass |
| No bucket goes negative, and every cache value equals its posting sum | `CHECK (balance_microdollars >= 0)` on the cache, asserted by `billing_ledger::an_adjustment_is_bounded_and_a_negative_one_refuses_the_floor` (`BalanceFloor`, nothing posted); `billing_ledger::the_reconciliation_view_reports_drift_and_repairs_nothing`; both write-path census tests assert zero deltas | pass |
| A grant is an audited operator action whose absolute and multiplier forms both resolve to one frozen microdollar amount | `billing_ledger::a_grant_posts_once_and_a_replayed_reference_posts_nothing` (absolute grant, `PeriodAlreadyOpen`, posting history); `resolve_grant` unit tests in `billing/ledger.rs`; `POST /admin/billing/grant` writes one `billing_plan_grant` audit row | pass |
| With accounting disabled, `local` behavior and every existing test are unchanged | `PublicationService::new` defaults both flags off, so no split read and no posting is added to the transaction; the full serial suite passes with the flag off in every pre-existing test, and `member_billing_panel` renders an empty string | pass |

## 3. Production implementation evidence

Storage (migration v75, `rust/assets/db/migrations/0075_prepaid_ledger.sql`,
SHA-256 `715a335c422fbbbe2b6440638637b80f3785faec3120cc40f6a455bd0398a47d`):
`billing_ledger_postings` with the bucket/kind vocabularies and
`UNIQUE(source_kind, source_id, bucket, kind)`; `billing_balance_cache` with
its non-negative `CHECK` and the trigger that maintains it;
`billing_account_settings`; `billing_plan_periods` with one open period per
account; `billing_reservation_splits` with `shortfall_microdollars`; and the
additive `commercial_plans.grant_microdollars` / `grant_multiplier_bps`.

Runtime:

- `rust/src/billing/ledger.rs` — postings, buckets, the split arithmetic,
  period open and expiry, adjustments, member balance, posting history, and
  reconciliation.
- `rust/src/coordinator/publication.rs` — the split is computed and written
  inside the publication transaction before the request insert, and an
  unfunded split returns `TransactionOutcome::InsufficientFunds` so the
  rollback leaves no row.
- `rust/src/coordinator/finalization.rs` — the debit, the shortfall record, and
  the split release ride the existing finalization transaction.
- `rust/src/coordinator/endpoints.rs` — `402`, `insufficient_balance`, and the
  optional `topup_hint_microdollars`, outside the provider-failure classifier
  and the account backoff.
- `rust/src/task_supervisor.rs` — the leased background loop also runs the
  period-expiry pass.
- `rust/src/server/` — `/admin/billing` gained balances, reconciliation, the
  grant and adjustment forms, and the member panel on `/my-account`;
  `[billing].allowance_accounting` is the switch.

Configuration: one restart-required leaf,
`billing.allowance_accounting` (default `false`), in
`rust/src/config_reload_policy.rs`, the compatibility fixture,
`rust/config.example.toml`, and the `check-config` `Accounting:` line.
Accounting is profile-independent: the tariff snapshot gate widens to
`billing_enabled || accounting_enabled`, while a settlement row still requires
the `public-paid` profile.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib billing:: -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
```

### Results

- `cargo fmt --all -- --check`: pass.
- Default and `--no-default-features` Clippy with `-D warnings`: pass, no
  warnings in either feature set.
- Full serial workspace suite: 106 test binaries report `test result: ok`, zero
  failures, run with `--test-threads=1`.
- `database_compatibility`: 14 passed, including the new
  `the_ledger_migrations_upgrade_a_populated_74_database_in_place`.
- `coordinator_publication`: 12 passed.
- `billing_ledger`: 4 passed. `billing_payments`: 4 passed.
- `billing::` library tests: 44 passed, including the two statement censuses. The same module also holds the milestone-10 top-up delivery tests, which are not evidence for this milestone.
- Tooling: 306 passed, 1 skipped.
- Release-docs validator: `status: pass`, 7 documents, no broken local link.
- Ruff format, Ruff check, and Pyright: pass.
- Not run, and why: `cargo deny check` and `cargo build --locked --release`
  are gated on dependency or feature changes, and this milestone changed
  neither; the `--no-default-features` test suite is not run because
  repository policy never runs it (CI compiles and lints only).

## 5. Defect found and fixed during this closure

**The balance-cache trigger failed on every debit** (severity: high, found
before publication, fixed inside this uncommitted migration).

The first version maintained the cache with one upsert:
`INSERT ... VALUES (NEW.amount) ON CONFLICT(account_id, bucket) DO UPDATE SET
balance_microdollars = balance_microdollars + NEW.amount_microdollars`. The
write-path census failed with `CHECK constraint failed:
balance_microdollars >= 0` on its first debit, because SQLite evaluates the
proposed row's `CHECK` before it takes an upsert's `DO UPDATE` branch, so the
negative delta was rejected even though the merged value was positive. A
standalone probe on SQLite 3.50.4 reproduced it outside the repository.

The trigger is now `UPDATE` then `INSERT`: the update adds to an existing
bucket, and the insert creates the row only for the credit that opens it, so
the floor still aborts a negative balance and still aborts a debit against an
absent bucket. The migration was never published, so no released migration was
edited; `checksums.json` and `rust/assets/runtime-manifest.json` were re-locked
in the same change set.

## 6. Reconciliation query and output

The reconciliation read is one statement in `billing/ledger.rs`:

```sql
SELECT account_id, bucket, SUM(cached), SUM(posted) FROM (
    SELECT account_id, bucket, balance_microdollars AS cached, 0 AS posted
      FROM billing_balance_cache
    UNION ALL
    SELECT account_id, bucket, 0 AS cached, amount_microdollars AS posted
      FROM billing_ledger_postings
)
GROUP BY account_id, bucket
ORDER BY account_id, bucket
```

Seeded database: one 40,000,000 plan grant, one 5,000,000 prepaid credit, and
one 2,000,000 prepaid debit. Captured local output:

```text
account  bucket          cached      posted      delta
user-1   plan_allowance  40000000    40000000    0
user-1   prepaid         3000000     3000000     0
```

Postings behind it, in insertion order:

```text
plan_allowance grant 40000000
prepaid adjustment 5000000
prepaid adjustment -2000000
```

Drift is reported and never repaired:
`billing_ledger::the_reconciliation_view_reports_drift_and_repairs_nothing`
edits the cache directly, observes a non-zero delta, and asserts the postings
are untouched.

## 7. Censuses and counts

- **Statement census.** `billing::write_path_tests` executes the ledger
  statements against a migrated database: grant, admission hold (no money
  moved), in-flight-hold contention, settlement across the snapshot, posting
  replay, cache equality, release, floor refusal, shortfall, and the
  reconciliation sum. 44 `billing::` library tests pass. Two of the 44 are the milestone-10 top-up delivery tests, cited only as a count here.
- **Reload census.** `billing.allowance_accounting` adds one
  restart-required row: 197 observations, 133 restart-required, 64 live, and
  `runtime_lifecycle_r005` plus the compatibility fixture agree.
- **Migration census.** 76 migrations, contiguous, with 76
  `checksums.json` entries and `schema_migration_count` 76 in the runtime
  manifest.

## 8. Residual findings

| Severity | Finding |
|---|---|
| medium | The debit path is proven at the transaction and integration level, not through a served runtime request. No request in this change set ran end to end against a live provider with accounting on, so the shortfall and the top-up hint are verified from the write path and the endpoint mapping rather than from a served exchange. |
| low | Verification is local (macOS arm64) only; no CI job ran for this change set. |
| low | `--no-default-features` is compiled and linted, not tested, matching repository policy. |
| low | Period rollover beyond the zero default is not implemented: `rollover_cap_periods` is stored and read but no pass carries an unused allowance forward. |
| info | Refund, chargeback, and proration exist only in the posting vocabulary; no production path posts them, which is the ADR-0015 posture (the operator's ledger owns those decisions). |

## 9. What this milestone does not claim

- It does not claim any payment capability. No payment instrument,
  cardholder datum, processor credential, processor SDK, checkout page, or
  top-up exists in this milestone; milestone 10 is the boundary that credits
  this ledger and it stays `blocked` until an operator-side run verifies it.
- It does not claim the settlement record changed. `billing_settlements`,
  `billing_settlement_delivery`, the contract-1 body, and the export format are
  exactly as milestone 7 closed them.
- It does not claim a production operator has reconciled a live balance. The
  evidence is a migrated database, the write path, the publication
  transaction, and the passing suite.
