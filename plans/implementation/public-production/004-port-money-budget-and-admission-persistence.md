# Public Production Milestone 4 — Port money, budget, and admission persistence

Status: implemented

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-4--port-money-budget-and-admission-persistence`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4 and 14 (billable usage is settlement evidence); SQLite topology preserved.
- `plans/000-long-term-specification.md#5-performance-posture` — no runtime or ceiling change.
- `plans/000-long-term-specification.md#6-non-goals` — no payment instrument, no second domain implementation.

Applicable ADRs:

- Proposed: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`.
- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` and `plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md`.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md`.

Primary class: invariant

## 1. Objective

Move all money, budget, plan, billing, settlement, personal-upstream grant/binding, and admission/coordinator persistence behind typed atomic repository operations. Preserve every SQLite-visible financial and request outcome while converting operations whose correctness currently relies on SQLite's serialized single gate into explicit atomic commands with a declared PostgreSQL locking or uniqueness requirement. This milestone does not yet run PostgreSQL; it makes the money and admission path safe and testable for the later backend.

## 2. Why this milestone is blocked

Hard dependency: `public-production` M003 must close so the persistence contract is established on real security/control-plane operations and the shared repository module has begun its domain split. The plan is ready once that closes: all owned modules and financial invariants are identified, and no decision or schema change is needed.

## 3. Current implementation evidence

- **Budgets and plans:** `rust/src/user_budget.rs` (~24 SQL call sites) owns budget rules, holds, usage, revision triggers, and settlement; `rust/src/instance_budget.rs` (~13) owns global/instance budget rules and usage; `rust/src/commercial_plan.rs` (~33) materializes plans into budget rules in one transaction under `with_transaction`.
- **Billing and settlement:** `rust/src/billing/mod.rs` (~47) and `rust/src/billing/ledger.rs` (~41) own append-only postings, cached balances, settlement, and account balance reads; `rust/src/billing/payments.rs` (~30) owns checkout/top-up/plan credit and consent; `rust/src/billing/delivery.rs` (~21) owns top-up delivery state; `rust/src/billing/tariff.rs` (~12) owns tariff revisions. Migration v75 adds the append-only posting ledger and trigger-maintained cached balance; unique source/idempotency indexes protect replay; migration v76 adds payment consent/top-up state.
- **Admission and coordinator:** `rust/src/request/admission_facts.rs` (~4) provides fused admission reads; `rust/src/coordinator/publication.rs`, `endpoints.rs`, `finalization.rs`, `failure.rs`, and `reconciliation.rs` write request, reservation, settlement, and failure state; `rust/src/billing/settlement.rs` and recording paths are invoked in finalization. `rust/src/personal_upstream.rs` (~31) owns personal-upstream grants/bindings alongside its local config-file mutation.
- **Existing tests:** `billing_ledger`, `billing_payments`, `billing_settlement`, `on_prem_budgets`, `on_prem_global_budgets`, request/budget integration tests, and billing write-path tests are the regression baseline.
- The SQLite single connection/gate serializes all writers today, so concurrent-caller tests on SQLite cannot prove PostgreSQL safety. Callers also use `with_transaction` and raw rusqlite row/params types across domain modules.

## 4. Invariants that must not regress

- No change to monetary amounts (integer microdollars), tariff/price calculation, plan/allowance rules, funding-source order, settlement record contract, refusal statuses (including `402` and `409`), idempotency semantics, ledger posting immutability, or audit rows.
- No double-spend, negative prepaid balance, duplicate posting/credit, double period open, lost shortfall, lost settlement, or over-release/under-release of reservations. A cost above the admission split remains a recorded shortfall, never an unrecorded negative bucket.
- No payment instrument, cardholder data, processor credential, new payment route/field, or new merchant-of-record behavior.
- SQLite schema v87, triggers, migration checksums, one connection/gate/worker, and all existing SQLite behavior stay unchanged in this milestone. The SQLite adapter owns trigger execution; the contract verifies observable results.
- No raw SQL or rusqlite type remains in owned modules after porting; no second billing/budget implementation is created.
- Every operation that can race declares the PostgreSQL primitive required to keep its invariant (row lock/conditional update/unique constraint/explicit serializable transaction) and is atomic inside one command. No caller reads a balance/budget and later writes a debit outside one command.
- No transaction or connection is held across provider submission or a streaming response; no secret, prompt, or raw body enters persistence/logs.

## 5. Scope

### In scope

- Typed repositories/operations for user budget rules/holds/usage/settlement, instance budgets, commercial plan materialization/periods, tariffs, ledger postings and cached balances, payment grants/consent/top-up state/delivery, admission facts and admission split reads, coordinator publication/finalization/reconciliation/failure/reservation/settlement writes, and personal-upstream grant/binding reads/writes.
- Typed operations for `personal_upstream.rs` database portions; its node-local config/env mutation remains a separate file operation and is not made cluster-safe here (`public-production` M007).
- Extraction of the money/coordinator portions of `rust/src/db/repositories.rs` into domain-owned persistence modules.
- Conversion of multi-step check-then-act flows into atomic domain commands with documented locking/constraint requirements and contract tests.
- Guard allowlist removal for all owned modules and contract coverage for financial invariants.

### Explicitly out of scope

- PostgreSQL adapter, SQL DDL, pool, or config leaves (`public-production` M006).
- Shared coordination ports/leases for quotas or capacity permits (`public-production` M007).
- Identity/session/policy/control-plane persistence (`public-production` M003).
- Public site/stats/catalog/health/dashboard/telemetry/task persistence (`public-production` M005).
- Changing billing policy, plan pricing, settlement contract, payment boundary, or operator billing-service integration.
- Schema/index migration, or fixing the high-concurrency pending-request convergence bug (`public-production` M008 owns the coordinator correctness fix; this milestone must keep the same transaction/terminal semantics ready for it).

## 6. Required production changes

- **Budget and plan operations:** typed read/write operations for budget rules, user/instance usage windows, holds, releases, settlement updates, plan materialization/assignment/unassignment, period open/expiry, and funding-source selection. Operations that reserve budget and record admission/request state must be one atomic command where they currently share a transaction; the operation records its PostgreSQL lock/constraint requirement.
- **Billing/ledger operations:** typed operations for tariff revisions, ledger posting append and balance read, trigger-maintained cache behavior, settlement recording/shortfall, posting/period/audit idempotency, payment credit grant/replay/conflict, consent/top-up enqueue, delivery state claim/update, and balance/top-up reads. Preserve the unique source reference and same-amount no-op/changed-amount conflict rules; PostgreSQL implementations must atomically enforce no double posting and no negative prepaid floor (row lock/conditional update/unique constraint).
- **Admission/coordinator operations:** typed operations for fused admission facts, publication/admission split, request status transitions, reservation acquire/release, finalization terminal update, failure recording, reconciliation of stale/pending rows, and settlement call. Each state transition must be idempotent and guarded by its current-state predicate (conditional update); cancellation/reconciliation must not double-release or double-settle. Preserve existing finalization supervision and error behavior; `public-production` M008 repairs convergence separately in these same owners.
- **Personal-upstream grants/bindings:** typed operations for grant create/read/revoke and binding lookup; keep config/env file mutation out of persistence.
- Move owned SQL from the listed modules and `db/repositories.rs` slices into typed repositories; keep domain validation, fee/price math, authorization checks, and error mapping in their owning modules. Do not move them into SQL triggers or backend-specific code.
- For each atomic operation, document the exact invariant and PostgreSQL concurrency primitive. Examples of the required design shape (names may follow existing module conventions):
  - ledger posting + cached balance update: transaction locks the account balance row (or uses an atomic conditional update) and inserts one idempotent posting by unique source key; cached balance never negative for prepaid debits, and shortfall is recorded without a negative bucket;
  - budget hold/admission split + request publication: one transaction/command reserves allowance/balance and records the request/reservation so a second concurrent admission sees the reservation;
  - settlement/finalization: conditional state transition from active/pending to terminal plus one idempotent posting/settlement; a replayed finalization is a no-op;
  - credit grant/replay: unique rail reference/shared idempotency check inside one transaction; changed amount conflicts before any posting/period/audit/balance change;
  - plan materialization/assignment: one transaction owns rule replacement and audit; period open is unique per plan period.
- Contract/behavior tests for every owned operation, including concurrent-session-shaped cases that Milestone 6 can run against PostgreSQL with two connections. On SQLite they may serialize behind the gate; tests must still assert the operation-level invariants and document that PostgreSQL concurrency execution is required later.
- Ensure query shapes/index use and read/write counts remain acceptable; do not add a schema index in this milestone. If an operation cannot be expressed atomically with v87 constraints, stop and register a migration/corrective plan.

## 7. Ordered work packages

### Work package A — Budget, plan, and admission facts

Intent: make admission/budget reservation semantics atomic and portable.

Required changes:

- Port user/instance budget rules/usage/holds/settlement, plan materialization/periods, admission facts, and funding-source selection to typed operations.
- Combine reads and writes that currently rely on a shared outer transaction into explicit atomic commands where callers currently do check-then-write; preserve existing refusal classification and plan/allowance semantics.
- Record PostgreSQL concurrency requirements for hold/release/settle races and period expiry.

Acceptance evidence: `on_prem_budgets`, `on_prem_global_budgets`, commercial-plan tests, and admission tests pass unchanged; owned modules are raw-SQL-free; contract tests assert one hold/release and no over-reservation.

### Work package B — Ledger, tariff, payments, and settlement

Intent: prove money movement and idempotency through typed atomic commands.

Required changes:

- Port tariff reads/writes, ledger postings/balance reads/cache trigger effects, settlement/shortfall, credit grants, replay/conflict, consent, top-up delivery state, and billing read/admin queries to typed operations.
- Keep trigger-maintained cache and posting uniqueness observable through the contract; PostgreSQL concurrency requirement notes name row locking/conditional updates/unique constraints and forbid caller-side balance checks.
- Preserve same-amount no-op and changed-amount conflict paths, period posting behavior, and top-up ask/confirm semantics.

Acceptance evidence: `billing_ledger`, `billing_payments`, `billing_settlement`, and billing write-path tests pass; contract tests cover duplicate posting, conflicting replay, negative-balance refusal, shortfall durability, and no balance mutation on conflict.

### Work package C — Coordinator persistence and request lifecycle writes

Intent: remove raw SQL from request admission/publication/finalization/reconciliation while preserving state-machine semantics.

Required changes:

- Port request row create/update/read, reservation lifecycle, admission publication transaction, terminal finalization, failure recording, settlement invocation, and reconciliation queries to typed idempotent state-transition operations.
- Ensure terminal/settlement/reservation updates have current-state guards so replay/cancel/reconcile cannot double-apply; preserve existing cancellation/timeout/streaming behavior and do not change transport/runtime.
- Keep `public-production` M008's convergence repair as the owner of pending-request root cause; leave clear seams/tests so its fix lands on typed operations rather than raw SQL.

Acceptance evidence: request-lifecycle/finalization/reconciliation/task tests pass; contract tests simulate replay/cancel/reconcile orderings and assert no double release/settlement; raw SQL removed from owned coordinator modules.

### Work package D — Personal-upstream grants, guard tightening, and porting evidence

Intent: complete the money/admission slice and make the boundary enforceable.

Required changes:

- Port personal-upstream grant/binding SQL from `personal_upstream.rs` and the `db/repositories.rs` remaining money/coordinator portions; leave node-local config/env mutation to its own function boundary.
- Remove owned modules from the raw-SQL/driver guard allowlist; add a deliberate re-introduction failure assertion.
- Add a financial-invariant contract test matrix and a concise PostgreSQL concurrency checklist for Milestone 6; confirm all owned modules are ported and all remaining allowlisted modules belong to Milestone 5.

Acceptance evidence: guard passes on implementation and fails on re-introduction; contract matrix covers all owned operations; module census confirms no raw SQL left in money/budget/billing/coordinator/personal-grant owners.

## 8. Failure, cancellation, restart, contention semantics

- Failed commands roll back the entire atomic operation: no partial posting, partial hold, partial budget usage, duplicate audit, or half-opened period. Existing public status/error mapping is preserved.
- Cancellation after admission but before upstream submission must release reservations through the existing lifecycle/reconciliation path; cancellation during/finalization must settle only what was incurred and must be idempotent. `public-production` M008 owns any convergence defect; this milestone must not worsen it.
- Restart/recovery replays reconciliation through idempotent state transitions; unique keys/conditional transitions prevent double settlement/release. Existing reconciliation leases remain in their owner; shared task leadership is Milestone 7.
- Contention: each operation names the PostgreSQL lock/constraint requirement; SQLite's single gate serializes; no connection/transaction is held across upstream I/O or streaming; canceling a waiting transaction must roll back/release the gate as today.
- No new persisted schema or background actor; restart loses nothing new.

## 9. Compatibility and migration

- No migration/schema/config/route/public response change. v87, checksums, ledger triggers, and SQLite database format stay compatible.
- Existing ledger/posting/settlement rows and audit records remain readable and writable with the same representation; idempotency keys and unique indexes unchanged.
- Internal Rust APIs become typed operations; callers keep behavior and status mapping.
- Rollback returns to prior SQL implementation without data conversion.

## 10. Required tests

- Focused integration targets: `billing_ledger`, `billing_payments`, `billing_settlement`, `on_prem_budgets`, `on_prem_global_budgets`, plus personal-upstream, plan, admission, coordinator lifecycle/finalization/reconciliation, and request-state targets as present.
- New/updated contract tests for all owned operations and the financial invariant matrix (double posting, conflicting replay, insufficient funds, shortfall, plan period uniqueness, hold release, settlement replay, reservation release, personal grant uniqueness).
- Existing DB compatibility and migration inventory tests.
- Tooling guard and full suite via `uv run pytest tests/tooling/ -q --tb=short`.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
git diff --check
~~~

Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `architecture/deep-dive-database.md` — atomic money/admission operations and declared PostgreSQL concurrency requirements.
- `architecture/deep-dive-billing.md`, `architecture/deep-dive-request-lifecycle.md`, `architecture/deep-dive-routing.md` — update persistence ownership wording only where behavior/ownership descriptions change; no policy change.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, closure/status on completion.

## 13. Acceptance criteria

- All owned money/budget/billing/payment/plan/coordinator/admission/personal-grant modules contain no raw SQL or rusqlite types and call typed persistence operations.
- Existing financial, billing, settlement, budget, plan, admission, personal-upstream, coordinator, and lifecycle tests pass unchanged.
- Every check-then-act financial/admission operation is one atomic command with its invariant, idempotency key/state guard, and PostgreSQL locking/constraint requirement documented and contract-tested.
- Same-amount replay no-op, changed-amount conflict, no negative prepaid balance, no duplicate posting/period/settlement, shortfall durability, plan allowance behavior, and operator payment boundary remain intact.
- No schema/migration/config/route/dependency change; guard allowlist shrinks and fails on deliberate re-introduction; full verification passes.

## 14. Stop conditions

Stop and report rather than improvise when:

- `public-production` M003 is open or the persistence contract cannot express an owned operation without raw SQL in the domain module;
- an invariant requires a schema/index change, new table, or changes to ledger/posting/settlement contract (register a migration/corrective plan or ADR instead);
- SQLite-visible behavior, status code, settlement evidence, or idempotency semantics would change;
- a financial operation cannot be made atomic without caller-side read-then-write;
- a transaction/connection would be held across upstream I/O or a stream;
- a test needs to weaken closed guards or edit historical closure records.

## 15. Closure evidence required

- Ported-module/operation list and diff summary; raw-SQL guard allowlist removal and deliberate failure check.
- Contract financial invariant matrix and concurrency-requirement documentation; focused test results for every owned domain.
- Full suite/tooling results; exact commands run with results (local vs CI truthfully); confirmation no schema/config/route/dependency change.
- Plan status, roadmap row, registry row, closure record.

## 16. Handoff notes

Preserve the domain math and policy in Rust modules; move only persistence and atomic sequencing. Never let a caller read a balance or budget and then write a debit in a later call; the command must own the check and mutation. SQLite tests will serialize and cannot prove PostgreSQL concurrency—so every operation must carry a stated concurrency primitive and the contract matrix must be rerunnable with concurrent sessions in `public-production` M006. Do not try to fix the high-concurrency pending-request convergence defect here; keep transaction/state seams clean for `public-production` M008. Leave personal-upstream file mutation local and unchanged; only its DB grant/binding operations are ported. Do not add indexes or triggers beyond existing v87; if a constraint is missing, stop and plan it rather than hiding it in application-level hope.
