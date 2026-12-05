# Public Deployment Milestone 11 — Free-Model Admission and Explicit Zero Pricing

Status: implemented

Repository baseline: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-11--free-model-admission-and-explicit-zero-pricing`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13 and 14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` (the explicit free marker on a priced fact)
- `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` (admission split, zero-value postings)

Primary class: capability

## 1. Objective

A model priced at zero is usable by a member who holds no plan allowance and no prepaid balance. Free is an explicit operator price of zero for one provider/model pair, never the absence of a price. For a free model the member's rate limit is the only gate; their balance is not consulted, and the request settles at zero without writing a posting.

## 2. Why this milestone is ready

- Hard dependency M009 is closed through `plans/closure/public-deployment/009-status.md`: the ledger, the admission split, the shortfall rule, and the `402` refusal exist.
- ADR-0015 is accepted and its decision 5 already makes the admission price snapshot run whenever allowance accounting is enabled.
- No open hard dependency. M010 is implementation-complete but blocked on an external operator run; free-model admission does not touch checkout, credit confirmation, or top-up delivery, so that block does not gate this milestone.

## 3. Current implementation evidence

- Admission order in `rust/src/coordinator/publication.rs::publish_attributed`: the per-user budget check, the instance budget check, the tariff snapshot read, the ledger split, then the request insert.
- The ledger split is sized from the budget hold or the projected cost: `hold_microdollars = budget_hold.map_or(projected_cost, |(_, hold)| hold.microdollars)`. The tariff snapshot read immediately above it retains only `tariff_revision` and the plan assignment; the `free` column is read but never consumed. A zero-priced model therefore still reserves a positive amount and a zero-balance member is refused with `402 insufficient_balance`.
- `rust/src/user_budget.rs::hold_for_admission` returns `estimate_microdollars.max(0)` when no hard cost rule exists, so the hold is the projected cost and not zero for ordinary members.
- `rust/src/billing/ledger.rs::admission_split`, `split_hold`, and the unit test `a_zero_hold_is_always_fundable` already accept a zero hold and report it funded. Nothing passes a zero hold today.
- `rust/src/billing/tariff.rs::validate_price` requires all four price columns to be exactly zero when `free` is true, so a free row cannot carry a hidden price.
- `rust/src/billing/settlement.rs::amount_microdollars` returns `0` for a free row before any per-component arithmetic.
- `rust/src/billing/ledger.rs::insert_posting` rejects a zero amount with `InvalidQuery`, and `settle_usage` already posts nothing when the settled amount is zero, marking the split `settled` with a zero shortfall. A free settlement is therefore already post-free.
- `rust/src/coordinator/finalization.rs` writes a settlement row only when `tariff_revision` is non-NULL; a model with no complete tariff row is unbillable and produces no settlement record.
- `rust/tests/coordinator_publication.rs::an_unfunded_admission_writes_no_request_and_consumes_no_attempt` proves the refusal rolls back every publication row `(0,0,0,0)` and releases the claim.
- `rust/tests/billing_ledger.rs` and `rust/tests/billing_payments.rs` cover split arithmetic, shortfall, and top-up delivery. Neither covers a zero-priced admission.
- `routing.unknown_request_reservation_microdollars` is declared in `rust/src/config.rs`, defaulted to `1_000_000`, present in `rust/config.example.toml`, and classified in `rust/src/config_reload_policy.rs`, but no runtime module reads it. It does not size any hold.

## 4. Invariants that must not regress

- A charge derives only from an immutable settlement record; no balance movement may derive from a projection, an estimate, or a plan display price.
- `free = true` requires all four price components to be zero, enforced at write and at read.
- A posting is never zero and a balance cache never diverges from the sum of its postings.
- A refusal returns before the request insert: no request row, no attempt row, no consumed provider attempt, and the routing claim is released.
- The settlement record stays `public-paid`-only; accounting stays profile-independent.
- The tariff revision captured at admission pins the price, so a later free-to-paid or paid-to-free edit cannot reprice an in-flight request.
- Free is per provider/model pair. A model free at one provider is not free at another.
- Operator cost protection is not weakened: a free request still counts toward the per-user and instance budget holds and usage, because the operator still pays the upstream.

## 5. Scope

### In scope

- A zero ledger hold for a request whose complete tariff row is explicitly free.
- A typed, stable refusal for a request under accounting whose model has no complete tariff row, instead of silently gating on balance and settling nothing.
- Operator-surface truthfulness: free and unpriced are visibly different states.
- Tests, diagnostics, and documentation for both.

### Explicitly out of scope

- Per-member or per-plan rate tiers (Milestone 12). A free model is subject to the same limits as any other model in this milestone.
- Token-per-second enforcement, concurrency caps, and upstream capacity.
- Any change to the deployment-profile vocabulary, the payment boundary, the tariff schema, or the settlement contract.
- Treating a missing tariff row as free. That is the defect this milestone removes.
- Retiring or wiring `routing.unknown_request_reservation_microdollars`. It stays unread; see section 14.

## 6. Required production changes

### Admission

- In `rust/src/coordinator/publication.rs`, retain the `free` value from the snapshot tuple together with `tariff_revision`.
- When accounting is enabled and the snapshot is complete and free, pass `0` as the split hold instead of the budget hold. Keep the budget permit and hold unchanged so operator cost accounting still records the projected usage.
- Keep writing the split row with zero amounts so release and settle remain uniform and auditable.
- When accounting is enabled and the snapshot is incomplete (no `tariff_revision`), return a new typed outcome instead of proceeding.

### Refusal vocabulary

- Add one outcome variant in `rust/src/coordinator/publication.rs` (`TransactionOutcome` and `PublicationError`), one endpoint variant in `rust/src/coordinator/endpoints.rs`, and map it to `409 Conflict` with the stable machine code `model_not_priced` and no amount, model id, or credential in the body.
- The variant is distinct from `InsufficientFunds`: a member cannot fix it, and it must not carry a top-up hint, enter account backoff, or be classified as a provider failure.

### Operator surface

- The tariff admin page and the tariff write path must render three distinct states per provider/model: priced, free (a stored complete zero row), and unpriced (no complete row). Unpriced must never be presented as free.
- The tariff listing that `eggpool` exposes must keep the same distinction in its machine-readable output.

### Ledger

- No production change is required in `rust/src/billing/ledger.rs`. The zero-hold path and the zero-settlement path exist. Add a regression test rather than new code.

## 7. Ordered work packages

### Work package A — Zero hold for an explicitly free model

Intent: remove the balance gate from a model the operator has priced at zero without weakening cost accounting.

Required changes: retain `free` from the snapshot; compute the split hold as zero when free; keep the split row.

Acceptance evidence: a member with no plan, no prepaid balance, and no budget rule is admitted to a free model, and the request row plus a zero-value split row exist.

### Work package B — Refuse an unpriced model under accounting

Intent: make the absence of a price a visible configuration fault rather than a silent free tier.

Required changes: the new outcome, the endpoint mapping, and the failure-taxonomy entries; no top-up hint, no backoff, no attempt consumption.

Acceptance evidence: an accounting-enabled instance refuses an unpriced model with `409` and `model_not_priced`, writes no request row, and releases the claim; the same request under accounting-off is unaffected.

### Work package C — Operator surface truthfulness

Intent: an operator can see which models are free and which are simply unpriced.

Required changes: the three-state rendering and the machine-readable listing; no new route.

Acceptance evidence: a rendered page and a listing show free, priced, and unpriced distinctly for three fixture rows.

### Work package D — Regression coverage

Intent: pin both behaviors so a later admission change cannot silently re-gate free models or silently free an unpriced one.

Required changes: the tests in section 10.

Acceptance evidence: each test fails when its production line is perturbed and passes on the baseline change.

### Work package E — Documentation and guards

Intent: the operator-facing contract matches the code.

Required changes: section 12.

Acceptance evidence: doc validation passes and the route/schema censuses are unchanged.

## 8. Failure, cancellation, restart, contention semantics

- Both refusals occur inside the existing publication transaction and roll it back, exactly as `InsufficientFunds` does: no request row, no attempt row, no routing decision row, claim released.
- A cancelled request with a zero split is released through `release_split`; nothing was posted, so release is the whole compensation.
- The free fact is pinned by `tariff_revision` at admission. A tariff revision published while the request is in flight cannot change what it settles at.
- Restart: no in-memory free state exists; the snapshot is read per admission from durable rows.
- Contention: the snapshot read stays inside the existing single admission transaction. No second connection, transaction, or network call is introduced.

## 9. Compatibility and migration

- No schema change and no migration. `billing_tariff_revisions` already carries `free`.
- No configuration key is added, changed, or removed.
- Behavioral change is confined to instances with `[billing].allowance_accounting = true`: a free model stops requiring balance, and an unpriced model starts refusing instead of gating on balance. Both are corrections; `CHANGELOG.md` must say so plainly.
- Existing deployments that enabled accounting without a complete tariff for every served model will see `model_not_priced`. That is the intended fail-closed outcome, and the diagnostic must name the configuration obligation without naming a member.

## 10. Required tests

- Unit, `rust/src/billing/`: a free row is zero-priced and a non-zero component is rejected; a zero split is funded.
- Integration, `rust/tests/coordinator_publication.rs`: a free-model admission with a zero balance succeeds and writes a request row with a zero split; a paid-model admission with the same account still returns `InsufficientFunds`; an unpriced model under accounting returns `model_not_priced` with `(0,0,0,0)` rows and a released claim.
- Integration, `rust/tests/billing_ledger.rs`: a zero settled amount posts nothing, marks the split `settled`, records zero shortfall, and leaves both cached buckets unchanged.
- Integration, `rust/tests/coordinator_publication.rs` or `rust/tests/billing_payments.rs`: a free completion under `public-paid` writes a settlement row with `free = 1` and `amount_microdollars = 0`.
- Negative: a free model still counts toward a hard per-user budget and toward the instance budget.
- Guard: no secret, prompt, or raw body enters a diagnostic for either outcome.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib billing:: -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `architecture/deep-dive-billing.md`: the admission hold rule for a free row, the unpriced refusal, and the fact that free does not bypass operator cost budgets.
- `docs/deployment.md`: the three tariff states and what `model_not_priced` means for an operator.
- `docs/api-reference.md`: the `409 model_not_priced` outcome beside `402 insufficient_balance`.
- `CHANGELOG.md`.
- `AGENTS.md` only if the billing entry needs one clause.

## 13. Acceptance criteria

- A member with no allowance and no balance completes a request to an explicitly free model.
- The same member is still refused on a priced model with `402` and code `insufficient_balance`.
- A model with no complete tariff row is refused under accounting with `409` and code `model_not_priced`, and no request or attempt row is written.
- A free completion under `public-paid` produces a settlement record with `free = 1` and amount zero, and no ledger posting.
- An operator can distinguish priced, free, and unpriced in the admin surface and the machine-readable listing.

## 14. Stop conditions

- Stop if the zero hold would also suppress the per-user or instance budget hold. Operator cost protection is not negotiable in this milestone.
- Stop if the refusal cannot be made without a second database transaction, a second connection, or a network call on the request path.
- Stop if the change requires a schema or settlement-contract change; that is a separate decision.
- Do not wire, repurpose, or remove `routing.unknown_request_reservation_microdollars` here. If the implementation appears to need a reservation for an unpriced model, stop: that contradicts the fail-closed rule and is a new decision.

## 15. Closure evidence required

- The focused and full serial command results, labeled local or CI.
- The four admission outcomes with row counts and claim state: free funded, priced unfunded, unpriced refused, accounting-off unaffected.
- The free settlement record and the absence of a posting, quoted from a real query.
- The admin and listing renders for the three tariff states.
- A statement of what the milestone does not claim: no rate tier, no TPS, no upstream capacity, no profile change.

## 16. Handoff notes

- Rust tests are serial. The billing and publication targets must be run before the workspace suite.
- The admission function is the single production boundary; do not add a parallel free check in the server or routing layers.
- Keep the new outcome out of the provider-failure classifier and out of account backoff, exactly as the `402` path is kept out.
- `insert_posting` rejects zero by design; do not relax it to make a free debit visible. The absence of a posting is the correct record.
- Do not touch `plans/subsystems/public-deployment-roadmap.md` milestone text beyond its status row.
