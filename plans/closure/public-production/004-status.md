# Public Production Milestone 4 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/004-port-money-budget-and-admission-persistence.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-4--port-money-budget-and-admission-persistence`

Repository baseline reviewed: `6f0b158c` (implementation head `7df3e84a`), schema head v87.

Implementation commits or pull requests:

- `c63be958` — start public-production M004: plan, registry, and roadmap active.
- `85c971ad` — port user/instance budget rules and usage, commercial-plan materialization, and admission-fact/funding-source persistence behind typed domain operations.
- `b44a48b9` — repoint the commercial-plan vocabulary guard to `rust/src/db/domains/commercial_plan.rs`.
- `b9111903` — port billing ledger, tariff, payments, and delivery persistence behind typed atomic operations.
- `424d1573` — port coordinator publication, finalization, reconciliation, and durable endpoint persistence behind typed operations.
- `d23a4363` — port personal-upstream grants/bindings and request repository persistence; shrink the boundary allowance to the M005 modules.
- `74309a99` — document M004 persistence ownership and the PostgreSQL concurrency checklist.
- `7df3e84a` — extend the reusable contract suite with the M004 operation catalog and nine financial invariant cases.

## 1. Executive finding

Milestone 004 is closed. Raw SQL and rusqlite types left every owned money,
budget, plan, billing, tariff, payment, delivery, coordinator, personal-grant,
admission-fact, and request-repository caller for typed operations under
`rust/src/db/domains/`. Fifteen persistence owner modules now hold that SQL,
declaring 102 operations across 15 namespaces: `user_budget.rs` (15),
`instance_budget.rs` (11), `commercial_plan.rs` (9), `funding_source.rs` (1),
`admission.rs` (2), `billing_ledger.rs` (17), `billing_tariff.rs` (4),
`billing_payments.rs` (10), `billing_delivery.rs` (8),
`coordinator_publication.rs` (2), `coordinator_finalization.rs` (1),
`coordinator_reconciliation.rs` (2), `coordinator_endpoints.rs` (2),
`personal_upstream.rs` (14), and `request.rs` (4). Each operation declares an
`OperationSpec` (a snapshot read or an atomic command with its locking or
uniqueness requirement and named constraints), exposes `ALL`, and states the
PostgreSQL primitive M006 must enforce.

The 15 changed owner modules outside `rust/src/db/` scan `(0, 0)` for SQL
quotes and driver imports. They keep domain math, validation, authorization
decisions, error mapping, node-local config/env mutation, and publish/rollback
sequencing. `db/repositories.rs` retains only the M005 catalog/model, ping,
dashboard, and usage slices plus shared types, and re-exports `Request` and
`RequestRepository` from `db/domains/request.rs`.

The reusable contract suite now covers 27 cases: the previous 18 plus nine
financial invariant cases (double posting, conflicting replay, insufficient
funds, shortfall durability, plan-period uniqueness, hold release, settlement
replay, reservation release, and personal grant uniqueness). Its
owned-operation catalog asserts the 102 M004 operations alongside M003. The
deliberately broken fixture fails the new `DoublePosting` case as well as the
earlier session case.

The raw-SQL/driver boundary guard's allowance shrank from 29 to exactly the 14
M005 modules, and a deliberate-reintroduction test keeps the 14 M004 modules
from returning. No schema migration, configuration leaf, route, dependency,
response, or runtime/ceiling behavior changed: schema head remains v87, the
protected-path diff is empty, and the single SQLite connection/gate/worker,
WAL/NORMAL, checkpoint/backup, and streaming bridge are untouched.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Owned money, budget, billing, plan, coordinator, admission, personal-grant, and request modules contain no raw SQL or rusqlite types and call typed persistence operations | boundary scanner `(0, 0)` for all 15 changed owners outside `rust/src/db/`; `rust/src/db/domains/` holds the SQL; `tests/tooling/test_persistence_boundary.py` passes | pass | SQL and row mapping live only under `rust/src/db/`; domain modules keep policy, validation, math, authorization, and error mapping. |
| Existing financial, billing, settlement, budget, plan, admission, personal-upstream, coordinator, and lifecycle tests pass unchanged | `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1`: 130 binaries ok, 2,124 passed, 0 failed, 3 ignored, exit 0 | pass | Includes the focused `billing_ledger`, `billing_payments`, `billing_settlement`, `on_prem_budgets`, `on_prem_global_budgets`, `on_prem_plans`, `fused_admission_read`, coordinator, personal-upstream, and persistence-contract targets. |
| Every check-then-act financial/admission operation is one atomic command with its invariant, idempotency key/state guard, and PostgreSQL locking or constraint requirement documented and contract-tested | `*_operation_spec` in all 15 persistence owners; `ALL` on every operation enum; `ContractCase::OwnedOperationContracts` in `rust/tests/persistence_contract.rs` asserts 102 M004 operations | pass | Each spec names `SnapshotRead` or `AtomicCommand { locking, constraints }`; the contract suite checks domain-prefixed unique names, coherent kind/concurrency, and non-empty declarations. |
| Same-amount replay no-op, changed-amount conflict, no negative prepaid balance, no duplicate posting/period/settlement, shortfall durability, plan allowance behavior, and operator payment boundary remain intact | nine new contract cases in `rust/tests/persistence_contract.rs`; existing billing/payment/budget/admission tests in the full suite; deliberately broken fixture fails `DoublePosting` | pass | Cases observe posted counts, balances, split states, reservation status, settlement counts, and grant rows through the existing public billing/coordinator APIs. |
| No schema, migration, configuration, route, dependency, or runtime/ceiling change | `git diff --stat 8da70de3..HEAD -- rust/assets rust/Cargo.toml rust/Cargo.lock rust/src/config.rs rust/src/server/mod.rs` is empty; schema head v87; full suite and tooling guards pass | pass | 87 migration files and `checksums.json` unchanged; no new connection, transaction, cache, or background task. |
| Boundary guard allowance shrinks and fails on deliberate reintroduction | `tests/tooling/test_persistence_boundary.py`: `ALLOWED_UNPORTED` 29 to 14 M005 modules; `PORTED_M004_MODULES` deliberate-reintroduction test; tooling `tests/tooling/` 600 passed, 1 skipped | pass | The remaining 14 entries are all M005 modules; no M004 module is allowlisted. |
| Default and no-default builds, formatting, strict lint, tooling, and release-doc validation pass | `cargo fmt --check`, strict Clippy (default, no-default), no-default `cargo check`, full serial suite, Ruff format/check, Pyright, `validate_release_docs.py`, `git diff --check` all exit 0 | pass | Local verification on macOS arm64; no CI run is claimed. |
| Documentation and closure records describe ported ownership and the M006 concurrency requirement accurately | `architecture/deep-dive-database.md` M004 section and PostgreSQL concurrency checklist; `architecture/deep-dive-billing.md`, `deep-dive-request-lifecycle.md`, `deep-dive-routing.md`, `architecture/overview.md` ownership updates | pass | The checklist names the atomic operation groups and the required PostgreSQL primitives; docs state that SQLite serializes writers and cannot prove cross-session concurrency. |

## 3. Production implementation evidence

- `rust/src/db/domains/user_budget.rs`: `UserBudgetOperation` (15 operations), `user_budget_operation_spec`; budget rules, holds, release, usage, and settlement persistence.
- `rust/src/db/domains/instance_budget.rs`: `InstanceBudgetOperation` (11 operations), `instance_budget_operation_spec`; instance/global budget rules and usage persistence.
- `rust/src/db/domains/commercial_plan.rs`: `CommercialPlanOperation` (9 operations), `commercial_plan_operation_spec`; plan materialization, assignment, removal, and period persistence.
- `rust/src/db/domains/funding_source.rs`: `FundingSourceOperation` (1 operation: `ReadFundingFacts`), `funding_source_operation_spec`; funding facts read by the admission composer.
- `rust/src/db/domains/admission.rs`: `AdmissionOperation` (2 operations: `CredentialRead`, `AdmissionFactsRead`), extended `admission_operation_spec`; one-gate credential/admission compose read.
- `rust/src/db/domains/routing_policy.rs`: added the connection-level `read_revision_with` read used by the admission composer; the operation count is unchanged.
- `rust/src/db/domains/billing_ledger.rs`: `BillingLedgerOperation` (17 operations), `billing_ledger_operation_spec`; postings, splits, settlement, release, spend preference, overflow, plan periods, adjustments, and expiry.
- `rust/src/db/domains/billing_tariff.rs`: `BillingTariffOperation` (4 operations), `billing_tariff_operation_spec`; tariff list/set/export and catalog-pair reads.
- `rust/src/db/domains/billing_payments.rs`: `BillingPaymentsOperation` (10 operations), `billing_payments_operation_spec`; credit grants, consent, top-up enqueue/result, and payment records.
- `rust/src/db/domains/billing_delivery.rs`: `BillingDeliveryOperation` (8 operations), `billing_delivery_operation_spec`; delivery claim, result, retry, and state persistence.
- `rust/src/db/domains/coordinator_publication.rs`: `CoordinatorPublicationOperation` (2 operations: `Publish`, `CompensatePostCommit`), `coordinator_publication_operation_spec`; publication transaction and post-commit compensation.
- `rust/src/db/domains/coordinator_finalization.rs`: `CoordinatorFinalizationOperation` (1 operation: `Finalize`), `coordinator_finalization_operation_spec`; one-transaction terminal finalization.
- `rust/src/db/domains/coordinator_reconciliation.rs`: `CoordinatorReconciliationOperation` (2 operations: `ClassifyBounded`, `FixBounded`), `coordinator_reconciliation_operation_spec`; bounded stale/pending classification and repair.
- `rust/src/db/domains/coordinator_endpoints.rs`: `CoordinatorEndpointOperation` (2 operations: `DurableAccountsRead`, `DurableModelsRead`), `coordinator_endpoint_operation_spec`; durable endpoint reads.
- `rust/src/db/domains/personal_upstream.rs`: `PersonalUpstreamOperation` (14 operations: `InstanceGrant`, `EffectiveGrant`, `StoredUserGrant`, `SetInstanceGrant`, `SetUserGrant`, `AuthorizationFacts`, `ListBindings`, `LoadSnapshot`, `NameIsBound`, `BindingIsActive`, `InsertBinding`, `WithdrawBinding`, `DeleteBinding`, `WithdrawUserBindings`), `personal_upstream_operation_spec`.
- `rust/src/db/domains/request.rs`: `Request`, `RequestRepository`, `RequestOperation` (4 operations: `GetById`, `ListRecent`, `CreatePending`, `Complete`), `request_operation_spec`; re-exported from `db` and `db::repositories`.
- `rust/src/db/domains/billing_write_path_tests.rs`: moved billing write-path tests; `rust/src/db/domains/mod.rs`: registers the new owners.
- `rust/src/db/repositories.rs`: retains the M005 catalog/model, ping, dashboard, and usage slices plus shared types; `Request`/`RequestRepository` are re-exported from `db/domains/request.rs`.
- Caller owners modified: `user_budget.rs`, `instance_budget.rs`, `commercial_plan.rs`, `billing/mod.rs`, `billing/ledger.rs`, `billing/tariff.rs`, `billing/payments.rs`, `billing/delivery.rs`, `billing/funding_source.rs`, `coordinator/publication.rs`, `coordinator/finalization.rs`, `coordinator/reconciliation.rs`, `coordinator/endpoints.rs`, `personal_upstream.rs`, and `request/admission_facts.rs`; they delegate to typed operations and keep their policy and mapping logic.
- `rust/tests/persistence_contract.rs`: 2,691 lines; 27 contract cases; M004 catalog over 102 operations in 15 namespaces; nine new financial cases; `BrokenFixture` fails `DoublePosting`; the suite documents that SQLite serializes writers and M006 must rerun concurrency-shaped checks with separate PostgreSQL sessions.
- `tests/tooling/test_persistence_boundary.py`: `ALLOWED_UNPORTED` 29 to 14 M005 entries (`catalog/reads.rs`, `health/repository.rs`, `operations/{backup,config_mutation,metrics,model_info_facts,terminal}.rs`, `public_offering.rs`, `public_site_content.rs`, `public_site_docs.rs`, `public_stats.rs`, `runtime.rs`, `server/dashboard/tests.rs`, `server/public_site.rs`); `PORTED_M004_MODULES` deliberate-reintroduction test.
- `tests/tooling/test_plan_bundle_vocabulary.py`: the commercial-plan persistence vocabulary guard now points at `rust/src/db/domains/commercial_plan.rs` and asserts the service policy plus `assign`/`unassign`/`with_transaction`/`source = 'plan'`/`user_admin_audit` persistence markers.
- Documentation: `architecture/deep-dive-database.md` adds the M004 persistence section and the PostgreSQL concurrency checklist; `architecture/deep-dive-billing.md`, `architecture/deep-dive-request-lifecycle.md`, `architecture/deep-dive-routing.md`, and `architecture/overview.md` update persistence ownership wording.

## 4. Verification executed

### Commands run

All commands were run locally on macOS arm64 (local verification; no CI run is claimed).

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
git diff --check
```

Boundary evidence commands: the persistence scanner over the 15 changed
non-`db/` owners; the `ALLOWED_UNPORTED` census in
`tests/tooling/test_persistence_boundary.py`; the protected-path
`git diff --stat`; the operation enumeration of the 15 `*Operation` enums and
the `ContractCase`/catalog read in `rust/tests/persistence_contract.rs`.

### Results

- Formatting check exited 0; strict Clippy (default and no-default) and the no-default `cargo check` exited 0.
- Full workspace serial suite: 130 test binaries reported `test result: ok`, 2,124 passed, 0 failed, 3 ignored, `cargo_exit=0`.
- Focused `persistence_contract` target: 6 passed, 0 failed, 0 ignored, exit 0 (`sqlite_contract_suite_runs_every_case`, `sqlite_contract_exposes_expected_capabilities_and_specs`, `fixed_clock_and_utc_window_boundaries_are_explicit`, and the three deliberately broken fixture cases).
- Tooling: `tests/tooling/` 600 passed, 1 skipped; Ruff format reports 119 files already formatted; Ruff check reports all checks passed; Pyright exits 0 with no errors (it printed a new-version warning); `scripts/validate_release_docs.py` reports pass over 7 documents; `git diff --check` is clean.
- Boundary scanner: all 15 changed non-`db/` owners report `(0, 0)`; `ALLOWED_UNPORTED` has exactly 14 entries, all M005 modules.
- Operation census: 102 M004 operations across 15 namespaces (`user_budget` 15, `instance_budget` 11, `commercial_plan` 9, `funding_source` 1, `admission` 2, `billing_ledger` 17, `billing_tariff` 4, `billing_payments` 10, `billing_delivery` 8, `coordinator_publication` 2, `coordinator_finalization` 1, `coordinator_reconciliation` 2, `coordinator_endpoints` 2, `personal_upstream` 14, `request` 4), matching the suite's assertion.
- Contract suite: 27 `ContractCase` values; M004 catalog assertion requires 102 operations; nine financial cases added; broken fixture fails `DoublePosting`.

No PostgreSQL adapter or concurrent-session execution was exercised in this
milestone; the contract suite runs on SQLite sequentially and every
operation's PostgreSQL locking/constraint requirement is declared for M006 and
M009. No live operator session was driven end to end.

## 5. Invariant review

- No change to monetary amounts (integer microdollars), tariff/price calculation, plan/allowance rules, funding-source order, settlement record contract, refusal statuses (including `402` and `409`), idempotency semantics, ledger posting immutability, or audit rows. The existing financial, billing, settlement, budget, plan, admission, personal-upstream, coordinator, and lifecycle tests pass unchanged in the full suite.
- No double-spend, negative prepaid balance, duplicate posting/credit, double period open, lost shortfall, lost settlement, or over-release/under-release of reservations. The nine new contract cases assert: duplicate source-key posting stays one posting and one balance change; a conflicting replay refuses with unchanged balance and posting count; an unfunded debit is refused at the zero floor with no posting; a cost above the split records a durable positive shortfall with a non-negative balance; a second open plan period is refused; releasing a hold leaves the split `released` with unchanged balance and posting count; a replayed settlement does not transition or post again; a reservation release leaves the reservation `released` while the request remains pending and the attempt completed; a repeated personal grant stores one row.
- No payment instrument, cardholder data, processor credential, new payment route/field, or new merchant-of-record behavior. The port moves existing payment persistence only.
- SQLite schema v87, triggers, migration checksums, one connection/gate/worker, WAL/NORMAL, checkpoint/backup, and the streaming bridge are unchanged; the protected-path diff is empty and the schema/migration/guard tests pass.
- No raw SQL or rusqlite type remains in an owned module: the scanner reports `(0, 0)` for all 15 changed owner modules, SQL and row mapping live only under `rust/src/db/`, and the boundary guard's allowance is exactly the 14 M005 modules.
- Every operation that can race declares its PostgreSQL primitive in `OperationSpec` and is one atomic command (or one snapshot read); coordinator publication and finalization run as one SQLite gate transaction in their `db/domains/coordinator_*.rs` owners with no provider, stream, or file I/O held across them; no caller reads a balance or budget and writes a debit in a later call outside one command.
- No transaction or connection is held across provider submission or a streaming response; no secret, prompt, raw body, cache key, or client-supplied request identifier enters the new persistence operations.

## 6. Failure and recovery review

- Failed commands roll back the entire atomic operation: the atomic commands are single SQLite gate transactions; the `ConflictingReplay`, `InsufficientFunds`, and `HoldRelease` contract cases prove refused operations leave balance and posting count unchanged, and existing failure-path tests pass unchanged.
- Replay and idempotency: `DoublePosting` proves one posting for a repeated source key; `SettlementReplay` proves a replayed settlement does not post or transition twice; `PersonalGrantUniqueness` proves one stored grant row; unique keys and conditional state guards are declared for PostgreSQL in each `OperationSpec`.
- Shortfall and settlement: `ShortfallDurability` proves a cost above the split records a positive durable shortfall and leaves the balance non-negative; finalization settles the billable split once.
- Cancellation after admission releases reservations through the existing lifecycle/reconciliation path; no lifecycle, cancellation, or timeout behavior changed, and the `public-production` M008 convergence defect was not modified.
- Restart/recovery: no new persisted state, background actor, retry task, or lease was introduced; reconciliation stays bounded and conditional (`ClassifyBounded`, `FixBounded`), and crash recovery still uses the existing migration/ledger path.
- Contention: every operation runs through the existing single SQLite gate; no new waiter or contention surface exists; each atomic command names its row lock, unique constraint, or optimistic version requirement for M006.
- Malformed input and authorization: validation and authorization stay in the owning domain modules; the personal-upstream binding decisions, the admission identity-vs-policy error split, and the one `ReadKind::CredentialAdmission` gate acquisition are preserved; read-only `read_revision_with` composes existing owner statements inside that one acquisition.

## 7. Migration and compatibility review

No schema, migration, configuration, protocol, route, dependency, or public
response change. Schema head remains v87 with 87 migration files and
`checksums.json` unchanged; the schema manifest, migration inventory, and
boundary tooling guards pass. The protected-path diff over `rust/assets`,
`rust/Cargo.toml`, `rust/Cargo.lock`, `rust/src/config.rs`, and
`rust/src/server/mod.rs` is empty.

Internal Rust APIs changed to typed `db::domains` calls; `db::repositories`
keeps its shared types and re-exports `Request`/`RequestRepository` through
`db` and `db::repositories`, so callers keep their behavior and error
mapping. Rollback is the reverse code change; no data conversion is needed.
No second billing/budget implementation was created, and the 14 remaining
allowlisted modules are unchanged M005 modules.

## 8. Security review

- No new endpoint, listener, outbound call, authority, role, CSRF rule, or operator surface.
- Secrets and credentials stay out of persistence additions, diagnostics, logs, and the contract suite: the new operations return stored verifier and digest material only to existing domain logic for identity/credential reads; token hashing, constant-time comparison, generation, and throttles remain in their owners; personal-upstream binding rows never store provider secrets.
- No raw prompt, request body, cache key, or API key is stored or logged by the new operations; the schema and row types carry no new secret field.
- Fencing and admission: `AdmissionOperation` keeps one `ReadKind::CredentialAdmission` acquisition and the identity-vs-policy error split; `funding_source.read_funding_facts` returns only the funding facts the request already needs; personal-upstream grant/binding authorization decisions stay in `personal_upstream.rs`.
- Audit behavior is preserved: plan assign/unassign/remove write their audit record atomically with the mutation; the contract suite's atomicity cases and the existing audit tests pass; security-event rows remain secret-free.
- DoS bounds and redaction are unchanged; no input surface was added, and `db/repositories.rs` and the read models retain their existing bounded query shapes.

## 9. Documentation and operations

- `architecture/deep-dive-database.md`: adds the M004 persistence ownership section (15 owner modules, 102 operations across 15 namespaces, SQL only under `rust/src/db/`, single-gate coordinator transactions, the 14-module M005 allowlist) and a "PostgreSQL concurrency checklist (public-production M006)" naming the atomic operation groups and required primitives, stating that SQLite serializes writers and M009 qualifies under load.
- `architecture/deep-dive-billing.md`: billing domain logic remains in `billing/*.rs` while persistence lives in `db/domains/billing_*.rs`; finalization sequencing stays in `coordinator/finalization.rs` inside `TransactionKind::Finalization`.
- `architecture/deep-dive-request-lifecycle.md`: admission credential/facts ownership and the `db/domains/request.rs` compatibility repository.
- `architecture/deep-dive-routing.md`: personal-upstream persistence in `db/domains/personal_upstream.rs`, validation/authorization and file mutation in `personal_upstream.rs`, node-local mutation until public-production M007, and no stored provider secrets.
- `architecture/overview.md` `9: updated persistence ownership wording for the domain owners and the `RequestRepository` re-export.
- `tests/tooling/test_persistence_boundary.py` and `tests/tooling/test_plan_bundle_vocabulary.py`: guard updates described in section 3; no behavioral assertion was weakened.
- No operator command, configuration key, diagnostic procedure, or recovery instruction changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The contract suite runs on SQLite sequentially; the 102 operations declare their PostgreSQL locking/constraint requirements but concurrent sessions are not exercised here. | SQLite's serialized gate proves operation outcomes, not the PostgreSQL concurrency contract. | Rerun the contract and concurrency-shaped cases with separate PostgreSQL sessions in public-production M006, and qualify under load in public-production M009. |
| low | 14 M005 modules remain in the unported allowance: `catalog/reads.rs`, `health/repository.rs`, `operations/{backup,config_mutation,metrics,model_info_facts,terminal}.rs`, `public_offering.rs`, `public_site_content.rs`, `public_site_docs.rs`, `public_stats.rs`, `runtime.rs`, `server/dashboard/tests.rs`, and `server/public_site.rs`. | Those modules still carry SQL/driver access; the guard permits their current counts and rejects any increase or new offender. | Port them in public-production M005, shrinking the allowance to zero. |
| low | `db/repositories.rs` retains the M005 catalog/model, ping, dashboard, and usage slices plus shared types. | Those slices are not yet behind domain-owned operations. | Move them to typed M005 owners; `Request`/`RequestRepository` already live in `db/domains/request.rs`. |
| low | Personal-upstream config/env file mutation remains node-local in `personal_upstream.rs`. | File mutation and publish/rollback sequencing are not cluster-safe. | Make cross-instance coordination safe in public-production M007; DB grant/binding operations are ported here. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 004 is closed and the next dependency may proceed. All exit
conditions are met: every owned money, budget, plan, billing, coordinator,
admission, personal-grant, and request module contains no raw SQL or rusqlite
types and calls typed operations; existing financial, billing, settlement,
budget, plan, admission, personal-upstream, coordinator, and lifecycle tests
pass unchanged; every check-then-act operation is one atomic command with its
invariant, idempotency key/state guard, and PostgreSQL locking/constraint
requirement documented and contract-tested; the financial invariant matrix
covers replay, conflict, fund floor, shortfall durability, period uniqueness,
hold release, settlement replay, reservation release, and personal grant
uniqueness; no schema, migration, configuration, route, dependency, or
runtime behavior changed; the allowance shrank to the 14 M005 modules and
fails on deliberate reintroduction; and default/no-default checks, the full
serial suite, tooling, and documentation validation pass.

The hard dependency that blocked `public-production` M005 — `public-production`
M004 closure — is satisfied. The registry's blocked-work row for M005 is
promoted to ready in the same commit as this record. `public-production` M006
remains blocked on M005 and ADR-0042 acceptance; M007 remains blocked on M006
and ADR-0043 acceptance; M009 remains blocked on M007 and M008; M010–M012
remain ready as recorded.

## 12. Registry updates

Applied in the same commit as this record: `plans/registry.md` moves the
public-production M004 row in the dependency-ready table to `implemented` with
this closure record; removes the public-production M005 row from the
blocked-work table; adds the M005 row to the dependency-ready table; adds
M004 to the recently-closed table; and updates the public-production subsystem
summary to record M004 closed and M005 ready;
`plans/implementation/public-production/004-port-money-budget-and-admission-persistence.md`
moves its status from `active` to `implemented`;
`plans/subsystems/public-production-roadmap.md` moves the M004 row to `closed`
with this record's path and promotes the M005 row to `ready`.
