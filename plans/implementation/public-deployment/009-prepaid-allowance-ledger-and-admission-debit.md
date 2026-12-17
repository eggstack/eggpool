# Public Deployment Milestone 009 — Prepaid Allowance Ledger and Admission Debit

Status: implemented

Repository baseline: `bd84aec1` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-9--prepaid-allowance-ledger-and-admission-debit`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 14: billable usage is settlement evidence, never an estimate)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
  (plan, billable usage record)

Applicable ADRs:

- `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md`
  decisions 1, 2, 3, 5, 6, and 7 (the ledger, the spend order, the grant,
  scope, internal postings, and service-credit posture)
- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`
  (unmodified: the settlement record and its delivery stay exactly as closed)
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (profile separation; this milestone introduces no profile)

Primary class: capability

## 1. Objective

One bounded outcome: an account can hold a plan allowance and a prepaid
balance, admission refuses a request when neither bucket can fund it, and a
completed request is debited exactly its settled amount against the split
captured when it was admitted.

Money enters the system in this milestone only through an audited operator
action. No payment processor, checkout, or card datum is involved: that is
milestone 10, which is why the ledger can be built, verified, and closed
against a ledger whose grants are operator-issued.

## 2. Why this milestone is ready

Hard dependencies are closed:

- M003 (plans as durable commercial policy bundles) closed through
  `plans/closure/public-deployment/003-status.md`, which supplies
  `commercial_plans` and `user_plan_assignments`.
- M007 (billing metering and settlement boundary) closed through
  `plans/closure/public-deployment/007-status.md`, which supplies the admission
  tariff snapshot, the settlement record, and the finalization write path.

ADR-0015 is accepted, so the spend order, the bucket split, and the payment
boundary are decided rather than open. There is no interface dependency on the
operator's billing service: this milestone's only external fact is an audited
operator grant, which is internal.

## 3. Current implementation evidence

**The money facts already exist, but only as flows.**
`user_budget_rules.max_microdollars` and `user_budget_usage.cost_microdollars`
(`rust/assets/db/migrations/0059_user_budgets.sql`) are a rate limit: they
accumulate per window and say nothing about a stock an account holds. A grep
for a balance concept across `rust/src/billing/`, `rust/src/commercial_plan.rs`,
and `rust/src/user_budget.rs` returns nothing.

**The hold machinery is the right shape to extend.**
`user_budget_reservations` (migration 0059) already carries one row per
`request_id` with `held_microdollars`, `observed_microdollars`, a
`status IN ('active','settled','released')`, and `expires_at`.
`user_budget::current_allowance` (`rust/src/user_budget.rs:514`) reads rules,
settled rows, and active holds in one SQLite call so a concurrent settlement
is not subtracted twice; that is the pattern the balance read follows.

**Admission already snapshots price and plan.** In
`rust/src/coordinator/publication.rs` the `billing_enabled` branch (around line
823) reads `BILLING_TARIFF_SNAPSHOT_SQL` and
`BILLING_PLAN_ASSIGNMENT_SQL`, then writes `requests.tariff_revision`,
`plan_id`, and `plan_assignment_version` with the request row, and immediately
afterwards inserts the budget reservation through
`user_budget::insert_reservation`. The whole path is one transaction on the
single SQLite gate.

**Finalization already prices and settles.** `rust/src/db/hot_statements.rs`
holds `BILLING_REQUEST_INSERT_SQL`, `BILLING_FINALIZATION_REQUEST_SQL`, and
`BILLING_SETTLEMENT_INSERT_SQL`. The settlement insert ends
`ON CONFLICT(request_id) DO NOTHING`, which is the idempotency shape the
postings copy. `billing_settlements.request_id` is `UNIQUE`.

**The plan product has price but no grant.** `commercial_plans` (migration
0071) carries `price_microdollars` and `interval IN ('none','day','week','month')`
as display metadata, and `user_plan_assignments` carries `version`.
`billing_settlements` already stores `plan_id` and `plan_assignment_version`,
so a settlement can name the plan it was admitted under.

**A downstream 402 does not exist, and an upstream one does.**
`EndpointError::BudgetExceeded` maps to `429` at
`rust/src/coordinator/endpoints.rs:206` with the typed code
`budget_exceeded` at line 251. `402` appears in the tree only as an *upstream
provider* status: `rust/src/health/backoff.rs:87` treats it as a health signal
and `rust/src/coordinator/failure.rs:528` classifies it. A downstream
insufficient-funds `402` is new and must be produced by the endpoint layer
without passing through provider failure classification.

**Configuration has no enablement leaf.** `[billing]` in
`rust/config.example.toml` has five leaves (`endpoint`, `token`, `token_env`,
`timeout_s`, `batch_size`) and is enabled by the `public-paid` profile, not by
a switch. Accounting has to be switchable independently of the profile, which
is the one gate ADR-0015 decision 5 widens.

**The write-path census is a guard.** `rust/src/billing/mod.rs` carries a
`write_path_tests` module that executes the exact statement constants against a
migrated database; a typo in one of them used to compile and fail only on a
live paid request. New statements join that census.

**Migrations stop at v74.** The next append-only migration is `v75`, and
`rust/assets/db/migrations/checksums.json` must gain its entry.

## 4. Invariants that must not regress

- A debit derives only from an immutable priced record. No estimate, telemetry
  total, or plan display price is ever billable.
- No floating point participates in a balance, a debit, or a grant.
- The single SQLite gate, the streaming mpsc bridge, and the `current_thread`
  runtime are unchanged. This milestone adds no writer, no second gate, and no
  background scheduler of its own.
- Admission performs no network call and never waits on a balance source
  outside SQLite.
- A balance is derived from postings; the cached bucket value must equal
  `SUM(amount_microdollars)` for that bucket at every observable point.
- `plan_allowance` never goes below zero; `prepaid` never goes below zero
  except through an audited adjustment.
- `local` and `public-invited` request behavior is byte-identical when
  accounting is disabled, and no response shape changes for an account with no
  balance configured.
- ADR-0014's settlement record, delivery classification, retry bounds, and
  idempotency key are untouched.
- No credential, card datum, prompt, or raw body reaches a ledger row, a
  diagnostic, or a log.

## 5. Scope

### In scope

- An append-only migration `v75` adding the posting ledger, the cached bucket
  balance, per-account overflow settings, plan-allowance periods, and the
  admission split table; plus additive columns on `commercial_plans` for the
  grant.
- Plan grant issuance from an audited operator action, with an explicit period
  start and end.
- Admission split computation and an insufficient-funds refusal.
- Finalization postings derived from the settled amount.
- Plan-allowance expiry at the period boundary.
- Operator surfaces: per-account balances, grant, adjustment, and a
  reconciliation view.
- Member surface: own balance and the overflow toggle.
- A `[billing]` accounting switch, its reload classification, and the
  documentation and guards that follow.

### Explicitly out of scope

- Any payment processor, checkout redirect, saved instrument, or card datum.
- Auto top-up and the inbound credit-grant endpoint (milestone 10).
- Tax, invoicing, credit notes, and rail refunds.
- Rollover policy machinery beyond a stored per-plan flag that defaults off.
- Prorating a grant for a mid-cycle plan change; ADR-0015 decision 3 defers it.
- Charging per request at any payment rail; ADR-0015 rejects it.
- Tenancy, multi-plan accounts, or transferring a balance between accounts.

## 6. Required production changes

### 6.1 Storage (migration `v75`, append-only)

Names below are proposed; the implementation may rename them, but the shape is
required and the checksums entry is mandatory.

- `billing_ledger_postings` — `posting_id INTEGER PRIMARY KEY`, `account_id`
  (the `users.id`), `bucket TEXT CHECK (bucket IN
  ('plan_allowance','prepaid'))`, `kind TEXT CHECK (kind IN ('grant','topup',
  'usage','expiry','refund','chargeback','adjustment'))`,
  `amount_microdollars INTEGER NOT NULL CHECK (amount_microdollars <> 0)`,
  `source_kind TEXT NOT NULL`, `source_id TEXT NOT NULL`, optional
  `plan_id`/`period_id`, `actor`, `created_at`. A `UNIQUE` index on
  `(source_kind, source_id, bucket, kind)` is the idempotency guarantee. The
  vocabulary is complete at creation so milestone 10 adds no rebuild.
- `billing_balance_cache` — `PRIMARY KEY (account_id, bucket)`,
  `balance_microdollars`, `updated_at`, maintained by an `AFTER INSERT` trigger
  on the postings table in the same transaction, matching the `policy_state`
  revision-trigger precedent in migration 0071.
- `billing_account_settings` — `account_id PRIMARY KEY`, `overflow_enabled
  INTEGER NOT NULL DEFAULT 1`. Milestone 10 adds its auto-top-up columns by
  `ALTER TABLE ... ADD COLUMN`.
- `billing_plan_periods` — `period_id TEXT PRIMARY KEY`, `account_id`,
  `plan_id`, `grant_microdollars`, `price_microdollars`, `multiplier_bps`,
  `period_start`, `period_end`, `state TEXT CHECK (state IN
  ('open','closed','expired'))`, `rollover_cap_periods INTEGER NOT NULL
  DEFAULT 0`.
- `billing_reservation_splits` — `request_id INTEGER PRIMARY KEY REFERENCES
  requests(id) ON DELETE CASCADE`, `account_id`,
  `plan_microdollars`, `prepaid_microdollars`, `period_id`, `overflow_enabled`,
  `state TEXT CHECK (state IN ('active','settled','released'))`, `expires_at`.
  A side table is chosen over new columns on `user_budget_reservations`
  because that table carries CHECK constraints and three indexes; rebuilding it
  would put the qualified budget path at risk for no benefit.
- `ALTER TABLE commercial_plans ADD COLUMN grant_microdollars INTEGER NOT NULL
  DEFAULT 0` and `ADD COLUMN grant_multiplier_bps INTEGER`. The grant is the
  authoritative quota (ADR-0015 decision 3); the multiplier is only how an
  admin expressed it, and it is frozen into `billing_plan_periods` when a
  period opens.

### 6.2 Admission

Inside the existing `billing_enabled` transaction in
`rust/src/coordinator/publication.rs`, and only when accounting is on:

- read the open plan-allowance period and the cached balances in one call;
- subtract the sum of `billing_reservation_splits` rows that are `active` and
  unexpired, so two concurrent admissions cannot spend the same microdollar;
- compute the split against `held_microdollars`: plan first, then prepaid when
  the account's overflow is enabled;
- write the split row with the request, in the same transaction;
- return a new `TransactionOutcome::InsufficientFunds` when neither bucket can
  fund the hold.

The split is a *proportional allocation of the hold*, not a second price: the
amount is the same `projected_cost` the budget path already computes. Nothing
moves a balance here.

### 6.3 Refusal

`PublicationError::InsufficientFunds` becomes
`EndpointError::InsufficientFunds`, mapping to `402` with a typed code
(`insufficient_balance`) and a machine-readable top-up hint carrying the
account's default top-up amount when one is configured. This is a downstream
refusal and must not be routed through `coordinator/failure.rs` or
`health/backoff.rs`, which own *provider* status classification.

### 6.4 Finalization

Inside the existing finalization transaction, when accounting is on: post the
usage debit for the settled amount against the snapshot split, and settle the
reservation-split row in the same statement group. A shortfall within the
reserved bucket is absorbed there; a shortfall beyond it draws prepaid only
when overflow was enabled at admission, and never below zero; a cost that
exceeds both is recorded as an invariant failure with a typed diagnostic,
never as a negative balance. When a settlement record exists it is the posting
source; when accounting is enabled under a profile that writes no settlement,
the completed request is the source, and a reconciliation test asserts the two
agree wherever both exist.

### 6.5 Expiry

Admission decides eligibility by predicate (`state = 'open'` and
`period_end > now`), not by whether an expiry posting has landed, so a
background tick can never race a request. The `expiry` posting runs in the
existing leased background loop and is idempotent on
`(source_kind='period', source_id=period_id, bucket='plan_allowance',
kind='expiry')`.

### 6.6 Operator and member surfaces

- `/admin/billing` gains a balances section: per account, the plan bucket, the
  prepaid bucket, the next period end, the overflow setting, and a
  recompute-on-render reconciliation flag for the rows shown.
- Grant and adjustment actions are fenced, audited, and validated
  (integer microdollars, non-zero, bounded).
- `/account` shows the member their own two buckets, the period end, and the
  overflow toggle. The toggle is the member's, per ADR-0015 decision 2, and is
  audited.

### 6.7 Configuration and reload

A new `[billing]` leaf (proposed `allowance_accounting`, default `false`) is
restart-required and must be classified in
`rust/src/config_reload_policy.rs`; the reload census test and any census
constant move with it. The leaf widens the admission snapshot gate: the
`billing_enabled` condition becomes "paid profile **or** accounting on", which
is exactly the single gate ADR-0015 decision 5 permits and nothing more.

### 6.8 Guards and statements

New statement constants join `rust/src/billing/mod.rs::write_path_tests`. The
migration census test in `tests/tooling/` learns about `v75`.

## 7. Ordered work packages

### Work package A — Schema and the posting primitive

Intent: make a balance a derived, immutable, idempotent fact.

Required changes: migration `v75` with the tables and columns in 6.1, the
checksums entry, a `rust/src/billing/ledger.rs` module owning signed integer
posting insertion, the cache trigger, and pure split arithmetic.

Acceptance evidence: inserting the same posting twice writes one row; the cache
equals `SUM(amount_microdollars)` after a mixed sequence; a zero amount is
refused by the CHECK; split arithmetic is unit-tested for plan-only,
prepaid-only, both, overflow-off, and a one-microdollar boundary.

### Work package B — Plan grant and operator surfaces

Intent: an operator can issue the dollar grant that makes an account fundable.

Required changes: `commercial_plans` grant columns with validation (the
absolute grant or the multiplier form, resolved once); period opening with an
explicit start and end; admin grant and adjustment actions with audit rows; the
balances section and the reconciliation flag.

Acceptance evidence: a $20 plan at 20000 bps opens a period granting
40_000_000 microdollars and freezes both numbers; a $0-price plan can carry an
absolute grant; a grant is audited; a replayed grant action posts once; the
reconciliation view flags a hand-corrupted cache and repairs nothing.

### Work package C — Admission split and the 402 refusal

Intent: a request is admitted only against money that exists, and the split is
fixed before it can change.

Required changes: the admission read, the active-hold subtraction, the split
write, the `TransactionOutcome`/`PublicationError`/`EndpointError` variants,
and the typed body.

Acceptance evidence: two concurrent admissions against one bucket fund one and
refuse the other; overflow off refuses rather than drawing prepaid; the refusal
is `402` with `insufficient_balance` and writes no request row and no provider
attempt; the same request after a grant succeeds.

### Work package D — Finalization postings and expiry

Intent: a completed request moves exactly the money it was priced at.

Required changes: the finalization posting path, shortfall rules, reservation
settlement, invariant-failure recording, and the idempotent expiry posting in
the existing background loop.

Acceptance evidence: the paid evidence request (15 microdollars) debits 15
across the snapshot split; a replay posts nothing; a cost above both buckets
records the failure and leaves both buckets at zero; an expired period stops
funding admission before its expiry posting lands.

### Work package E — Member surface and the overflow toggle

Intent: the account holder sees the truth and controls the overflow.

Required changes: `/account` balance display and audited toggle.

Acceptance evidence: toggling off stops prepaid overflow on the next request;
the toggle cannot be flipped by an unauthenticated caller; the page renders
zero balances for an account with none.

### Work package F — Configuration, documentation, and guards

Intent: the switch is safe to leave off, and the tree stays honest.

Required changes: the `[billing]` leaf, reload classification, census update,
docs, and the guards in section 12.

Acceptance evidence: `check-config` reports the new leaf; a change to it is
classified restart-required; the census count matches; docs describe the
disabled default.

## 8. Failure, cancellation, restart, contention semantics

- **Cancellation before finalization.** The split row is `released` and no
  posting exists; the balance is unchanged because admission never moved it.
- **Crash between finalization and posting.** Both are one transaction, so the
  state is either both or neither; a restart re-runs finalization through the
  existing idempotent path.
- **Duplicate finalization.** The posting's unique key refuses the second
  write; the settlement's `ON CONFLICT(request_id) DO NOTHING` already refuses
  its own.
- **Stale split row.** A row whose `expires_at` has passed is excluded from the
  available computation by predicate, so a crashed request cannot hold money
  forever.
- **Concurrent admission.** The read and the insert share one SQLite
  transaction, so the active-hold sum cannot be observed between them.
- **Restart.** The cached balance is derived; a restart needs no repair step,
  and the reconciliation view is a check, not a recovery.
- **Grant during an in-flight request.** The split was already fixed, so the
  grant applies to the next request, not the running one.

## 9. Compatibility and migration

- Append-only migration `v75`; v1–v74 are not edited. `checksums.json` gains
  the entry in the same commit.
- `ALTER TABLE ... ADD COLUMN` on `commercial_plans` is additive with defaults,
  so an existing row reads as a zero grant and an account with no balance
  behaves exactly as today.
- No public request or response shape changes for an account with no balance
  and accounting off. The new `402` is reachable only when accounting is on.
- `billing_settlements`, `billing_settlement_delivery`, and the delivery client
  are untouched; the settlement export format does not change.
- `--no-default-features` parity is required: the ledger compiles and its
  tests run with no default features.

## 10. Required tests

- `rust/src/billing/ledger.rs` unit tests: split arithmetic, posting
  idempotency, cache equality, non-negative floors, integer bounds.
- `rust/tests/billing_ledger.rs` (new): admission refusal and acceptance,
  concurrent-admission contention, cancellation release, finalization debit
  and replay, expiry predicate, and the reconciliation assertion.
- `rust/tests/billing_settlement.rs`: unchanged tests must still pass, proving
  the settlement contract did not move.
- `rust/src/billing/mod.rs::write_path_tests`: new statement census.
- `rust/tests/user_budget*.rs` and the budget admission targets: no regression
  in hold, settle, or release.
- Migration test: apply `v75` over a v74 database with existing requests,
  plans, and settlements; re-run; assert idempotence and checksum coverage.
- Reload census test: the new leaf is restart-required.
- Negative security tests: an unauthenticated toggle, a cross-account balance
  read, and a non-integer amount are all refused.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `architecture/deep-dive-billing.md`: the ledger, the buckets, the split, the
  refusal, and the reconciliation view.
- `docs/deployment.md`: what accounting does, what it does not do, and that
  money enters only through an operator grant until milestone 10.
- `rust/config.example.toml`: the new `[billing]` leaf. This is a hashed
  runtime-manifest asset, so `rust/assets/runtime-manifest.json` must be
  re-locked in the same commit.
- `CHANGELOG.md`.
- Roadmap `§2`, `§5`, `§7`, `§12` and the registry row move with the status.

## 13. Acceptance criteria

- A completed request realizes exactly the settlement amount across the two
  buckets, in the proportion captured at admission, and a replay realizes
  nothing.
- An unfunded request is refused with `402 insufficient_balance`, writes no
  request row, and consumes no provider attempt.
- With overflow disabled, an exhausted plan refuses instead of drawing prepaid.
- No bucket goes negative, and every cache value equals its posting sum.
- A grant is an audited operator action whose absolute and multiplier forms
  both resolve to one frozen microdollar amount.
- With accounting disabled, `local` behavior and every existing test are
  unchanged.

## 14. Stop conditions

Stop and report rather than improvise when:

- the split cannot be fixed in the existing admission transaction without a
  second write path;
- a posting would have to move a balance on hold rather than on settlement;
- the settlement record would have to change shape to carry the split;
- a migration would need to edit a published one or rebuild
  `user_budget_reservations`;
- revision, refund, or chargeback semantics beyond the stored vocabulary turn
  out to be required for closure.

## 15. Closure evidence required

- The migration `v75` checksum entry and a migration-over-existing-data test.
- Per-criterion evidence for section 13, labelled local or CI truthfully.
- The `billing_settlement` suite passing unchanged, as proof the closed
  contract did not move.
- A statement-census result, a reload-census result, and the full serial suite
  totals.
- The exact reconciliation query and its output on a seeded database.
- Residual findings, severity-tagged.

## 16. Handoff notes

- Rust tests are serial: `--test-threads=1`.
- The single SQLite gate admits no second connection; do not add one.
- `402` is overloaded in this tree: the new downstream refusal must not touch
  `health/backoff.rs` or `coordinator/failure.rs`.
- Do not display, log, or store a payment credential in this milestone; there
  is none to display yet.
- Keep `commercial_plans.price_microdollars` as display metadata; the grant is
  a separate fact, and the settled amount remains the tariff-derived cost.
- Preserve the closed M003 and M007 guarantees: a plan still materializes
  budget rules, and a settlement is still immutable.
