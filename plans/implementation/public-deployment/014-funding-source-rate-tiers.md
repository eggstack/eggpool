# Public Deployment Milestone 14 — Funding-Source Rate Tiers and Member-Directed Spend Order

Status: implemented

Implementation status: implemented on the working tree at repository baseline
`941b5403504701fa3b8b6fefe12fbd184d3d92cb`. M012 reached `implemented`, which
was this plan's only remaining hard dependency. No closure is claimed, because
there is no commit and therefore no closure record; section 2 below is retained
as the pre-implementation record.

Repository baseline: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-14--funding-source-rate-tiers-and-member-directed-spend-order`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13 and 14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md` — accepted 2026-12-03. It supersedes ADR-0015 decision 2's fixed order, and this plan implements it as written.
- `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` — decisions 1, 3, 4, and 6 stay in force; decision 2's fixed order is superseded by ADR-0016.
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`

Primary class: capability

## 1. Objective

Which rate ceiling a request runs under follows the source that funds it. A
member who holds both a plan allowance and a prepaid balance draws the plan
first by default and runs at the plan's tighter ceiling; once the plan is
exhausted, requests draw prepaid and run at the higher prepaid ceiling. The
member can invert that order deliberately, in the member panel, to buy the
higher ceiling for a burst, either until they change it back or for a chosen
duration after which the default order returns on its own. Every request
stores the order it was admitted under, and money is decided exactly as it is
today.

## 2. Why this milestone is not yet ready

- The decision is settled. ADR-0016 was accepted on 2026-12-03, superseding
  ADR-0015 decision 2's fixed order, so the contract this plan implements is in
  force. Nothing about the spend order remains a planning question.
- Hard dependency on Milestone 12, which introduces the ceilings this
  milestone selects between. M012 is `ready` and not implemented.
- Hard dependency on Milestone 9, closed through
  `plans/closure/public-deployment/009-status.md`: the ledger, the split, and
  the reservation record exist.
- Soft dependency on Milestone 11: once a free model holds zero, it draws on
  neither bucket, and this plan states the ceiling that applies instead.
- Unblock criterion: M012 reaches `implemented`. That is the only remaining hard dependency.

## 3. Current implementation evidence

- `rust/src/billing/ledger.rs::split_hold` is pure and takes
  `overflow_enabled`; it allocates the plan bucket first and prepaid only for
  the remainder. There is no order parameter and no way to express
  prepaid-first.
- `rust/src/billing/ledger.rs::admission_split` reads
  `billing_account_settings.overflow_enabled`, takes both `bucket_balance`
  reads, and writes `billing_reservation_splits` with the amounts, the period,
  and the overflow flag. A missing settings row reads as overflow enabled.
- `rust/src/billing/ledger.rs::settle_usage` reads the stored split, including
  `overflow_enabled`, and applies the same plan-first order to the settled
  amount. It is the only other place the order is expressed.
- `rust/assets/db/migrations/0075_prepaid_ledger.sql` defines
  `billing_account_settings` (the per-account spending preference with the
  overflow boolean), `billing_reservation_splits` (amounts, period, overflow
  flag, state, expiry, shortfall), `billing_balance_cache` keyed by account and
  bucket, `billing_plan_periods`, and the postings table. v76 is the closed
  payment boundary; v77 to v79 are claimed by M012, routing-policy-capacity
  M003, and M013, and M011 adds no migration, so this milestone takes the next
  free version (v80 at the time of writing).
- `rust/src/commercial_plan.rs` writes the plan's profile into
  `user_profile_assignments` and keeps the operator's displaced assignment in
  `user_plan_assignments.displaced_profile_id`; clearing a plan restores it.
  Both profiles are therefore already recoverable per member.
- `rust/src/model_policy.rs::snapshot` resolves one profile per member and is
  cached by `policy_state.revision`. Under M012 it would also carry that
  profile's three ceilings.
- `rust/src/server/dashboard/billing.rs::set_member_overflow` is the existing
  member write for the overflow boolean, routed at
  `POST /account/billing/overflow` and mounted only when
  `ServerState::accounting_enabled()`. `rust/src/server/dashboard/render/billing.rs`
  renders the control and the current state.
- `rust/src/request/admission_fairness.rs` enforces the per-principal and
  global request-rate buckets before the body is read; M012 adds the profile
  ceiling there. Nothing at that point knows which bucket will fund the
  request.
- No preference, timer, acknowledgement, or funding-source ceiling exists
  anywhere in the tree.

## 4. Invariants that must not regress

- A debit derives from the immutable split record. The split names the order
  in force, and the settlement posts exactly that order and those amounts.
- The order and the amounts are decided inside the admission transaction, so a
  preference change, an expiry, or a concurrent request cannot change what an
  admitted request was charged against.
- The member cannot raise a ceiling. The preference chooses between two
  operator-set ceilings; it never widens either.
- Model authorization does not follow the funding source. The entitlement in
  force is unchanged by the preference.
- With no preference stored, behavior is identical to the baseline, including
  the existing overflow route and its tests.
- One writer per fact: the preference owns the order, the split owns the
  amounts, and the legacy boolean is derived rather than independently
  writable in the new path.
- A request never draws on a bucket it has no balance in, and no bucket goes
  negative.
- The concurrency ceiling is enforced against one pool, so a burst cannot
  double a member's concurrent work.
- No password, token, address, or payment datum enters a preference row, an
  audit row, or a diagnostic. The preference records a choice, its expiry, and
  an acknowledgement instant, nothing else.

## 5. Scope

### In scope

- Three nullable preference columns on `billing_account_settings`: the
  three-state order, an optional absolute expiry, and the acknowledgement
  instant.
- One recorded order column on `billing_reservation_splits`.
- An order parameter in `split_hold` and in the settlement path, with the
  prepaid-first allocation and its fallback to plan allowance.
- Lazy expiry evaluation from the stored timestamp; no scheduler and no
  background write.
- Two ceiling sources in the policy snapshot and a pure resolver that selects
  one from the effective source.
- The predicted source for the two process-local rate buckets, and the exact
  source for money and concurrency.
- A member panel control with the three states, the required acknowledgement,
  the duration presets, a custom duration, and no-expiry.
- Read-only administrator visibility of a member's preference.
- The legacy overflow route mapped onto the new states and guarded as a single
  writer.
- Tests, documentation, and guards.

### Explicitly out of scope

- Prepaid access to models outside the assigned plan's entitlement.
- An administrative write of a member's preference.
- Per-source durable rate counters; the two rate buckets stay process-local.
- Any automatic selection by time of day, queue depth, upstream health, or
  price.
- A second concurrency pool per source. Decision 5 of ADR-0016 is one pool.
- Any change to the tariff, the settlement record, the payment boundary, or
  the grant arithmetic.
- Proration, rollover, or plan upgrade semantics.

## 6. Required production changes

### Storage

- Append-only migration (v80, or the next free version at implementation time)
  adding to `billing_account_settings`: `spend_preference` constrained to
  `auto`, `plan_only`, and `prepaid_first`; `spend_preference_until` nullable;
  and `spend_preference_acknowledged_at` nullable.
- Constraints: the expiry is present only for `prepaid_first`; the
  acknowledgement is present whenever the preference is `prepaid_first`. Both
  are CHECK constraints, so an unacknowledged or malformed state cannot be
  stored even by a direct write.
- Adding `spend_order` to `billing_reservation_splits`, constrained to
  `plan_first` and `prepaid_first`, defaulting to `plan_first` so every
  existing row keeps its meaning.
- Adding a nullable `prepaid_profile_id` to `policy_state`, following the exact
  shape of `0063_default_member_profile.sql`: the column plus an after-update
  revision trigger, so the existing snapshot cache invalidates on a change.
  `ON DELETE RESTRICT`, so a designated tier cannot be deleted while it is in
  use.
- `rust/assets/db/migrations/checksums.json` and
  `rust/assets/runtime-manifest.json` re-locked together.

### Spend order

- `split_hold` gains an order parameter. `plan_first` reproduces today's
  arithmetic exactly; `prepaid_first` allocates prepaid first and plan
  allowance for the remainder, with the same funded rule (`plan + prepaid >=
  hold`). The function stays pure and unit-testable.
- `admission_split` resolves the effective preference: the stored value, or
  `auto` when it is absent, with a stored `prepaid_first` whose expiry is not
  after `datetime('now')` treated as `auto`. It derives the overflow fact from
  the effective preference (`plan_only` means no) and writes both the derived
  flag and the order into the split row.
- `settle_usage` reads `spend_order` from the split and applies that order to
  the settled amount, including the existing rule that an unspent portion of
  the hold is available to the second source. The order is never re-derived
  from current settings.
- The shortfall rule is unchanged in shape: an amount beyond both sources stays
  a recorded shortfall. Under `prepaid_first` the second source is plan
  allowance, which has its own non-negative floor.

### Ceilings

- The policy snapshot carries two ceiling sets: the profile assignment in
  force, and the prepaid set. The prepaid set is `policy_state.prepaid_profile_id`
  when it is designated; otherwise it falls back to the member's own profile
  (the displaced assignment when a plan is assigned, the member's assignment
  otherwise, and the default member profile last).
- A pure resolver selects the set: plan ceilings for a plan-funded request,
  the prepaid set for a prepaid-funded or free request, and plan ceilings when
  the split drew on both sources because the plan's remainder was smaller than
  the hold.
- The concurrency check inside the admission transaction uses the split that
  transaction produced, and counts the member's active reservations across
  both sources.
- The request-rate and token-rate buckets use the predicted source. The
  prediction reads the preference and the two cached balances in one indexed
  read, only when allowance accounting is enabled and the caller is an
  attributable member; with accounting disabled the member's own ceilings apply
  and no read is added.
- A zero hold (an explicitly free model) uses the prepaid set and performs no
  prediction, because neither bucket will be drawn.

### Member surface

- The billing page renders the effective order, the plan ceiling set and the
  member ceiling set as facts (no configuration detail beyond the numbers the
  member is subject to), and the expiry state, including an expired burst shown
  as ended rather than active.
- `POST /account/billing/spend-order` accepts the three states, an optional
  duration in minutes, and the acknowledgement flag. It requires the session
  and the dashboard CSRF discipline, writes the row and one audit entry in the
  same transaction, and refuses `prepaid_first` without the acknowledgement.
- Selecting `prepaid_first` reveals the price warning and the duration choice.
  The warning states that prepaid is charged at the API price while plan
  allowance is a discounted grant, that the same work may therefore cost more,
  that unused plan allowance is not consumed, and that a free model consumes
  neither.
- Duration choices are five, fifteen, thirty, and sixty minutes, a custom
  duration bounded to a day, and no expiry. The server accepts minutes and
  stores the absolute instant it computes.
- The existing `POST /account/billing/overflow` keeps working and writes `auto`
  or `plan_only`. A guard asserts one writer per column set.

### Administrator surface

- The profiles page gains a prepaid-tier designation beside the default member
  profile: one select, one POST route, and one audit row per change, following
  the existing `POST /admin/profiles/default` shape. Clearing it returns to the
  member-own fallback.
- The administrator member page shows the member's order, expiry, and
  acknowledgement instant read-only.

## 7. Ordered work packages

### Work package A — Storage and derived facts

Intent: the order and its consequence are durable, constrained, and readable
without ambiguity.

Acceptance evidence: fresh and upgrade migrations; the CHECK constraints refuse
an expiry on `auto` and an unacknowledged `prepaid_first`; every pre-existing
split row reads `plan_first`.

### Work package B — Split and settlement order

Intent: prepaid-first allocates and settles correctly, and the default is
byte-for-byte today's arithmetic.

Acceptance evidence: unit tables for both orders across empty, partial, and
exact-cover balances; a prepaid-first admission leaves the plan bucket
untouched; the settlement posts the snapshotted order; a prepaid-first request
whose actual cost exceeds the prepaid hold draws plan allowance second.

### Work package C — Expiry

Intent: a burst ends on its own without a scheduler.

Acceptance evidence: a stored expiry one second in the past orders as `auto`;
one second in the future orders as `prepaid_first`; a request admitted before
the expiry keeps its order through settlement; restart does not change any of
it.

### Work package D — Two ceiling sources and the resolver

Intent: the ceiling a request runs under follows its funding source, and model
authorization does not move.

Acceptance evidence: with plan ceilings of two and member ceilings of eight, a
plan-funded request is limited to two and a prepaid-funded one to eight; a
prepaid-funded request cannot call a model outside the plan's entitlement; a
free model uses the member ceilings; a profile edit invalidates the snapshot as
it does today.

### Work package E — Prediction for the rate buckets

Intent: the minute and second buckets use the right ceiling without a second
admission transaction.

Acceptance evidence: the predicted source matches the split in the ordinary
case; a forced disagreement mis-tiers only the rate budget and never the money
or the concurrency ceiling; with accounting disabled no read is added and the
member ceilings apply; the measured cost of the added read is recorded.

### Work package F — Member surface, administrator visibility, documentation

Intent: the member can buy a burst deliberately, and the operator can answer a
question about it.

Acceptance evidence: render and POST for each state, refusal without the
acknowledgement, refusal without CSRF, an expired burst rendered as ended, the
administrator page read-only, the prepaid-tier designation audited and
clearable, and the legacy route still writing the two legacy states.

## 8. Failure, cancellation, restart, and contention semantics

- A preference write is one transaction with its audit row; a failure leaves
  the previous state intact.
- A cancelled or failed request releases its hold and posts nothing; the order
  it snapshotted has no effect after release.
- A restart changes nothing: the preference, the expiry, and the acknowledgement
  are durable, and expiry is evaluated from the stored instant.
- Two concurrent admissions for one member are serialized by the existing
  admission transaction, so they cannot jointly overdraw a bucket or disagree
  about the order.
- A prediction that disagrees with the split is bounded to one request's rate
  budget. The plan requires a diagnostic counter for it so the operator can see
  whether it happens at all; the counter is secret-free and carries no amount.
- An expiry that passes while requests are in flight affects only requests
  admitted after it, because each request snapshots the order it was admitted
  under.
- A prepaid balance reaching zero mid-burst is not an error: the next request's
  split falls back to plan allowance, which is the fallback the member was
  promised.

## 9. Compatibility and migration

- Additive columns only; no table rebuild, no CHECK vocabulary change on an
  existing column.
- An absent preference reads as `auto`, which is today's behavior, so an
  upgraded instance changes nothing until a member sets one.
- The existing overflow route keeps its path, its CSRF requirement, and its
  two states; it writes the same fact through the same writer.
- No public request or response shape changes. A `402` under `plan_only` is
  newly reachable while a prepaid balance is positive, and the operator
  documentation must say so because it will otherwise read as a bug.
- The settlement record, the tariff, the payment boundary, and the grant
  arithmetic are untouched.

## 10. Required tests

- Unit, `rust/src/billing/ledger.rs`: the two order tables; the derived
  overflow fact; expiry classification at both sides of the boundary.
- Unit, policy resolution: the resolver matrix over plan-only, prepaid-only,
  both, a mixed hold that draws on both sources, and neither, plus a zero hold.
- Integration, `rust/tests/billing_ledger.rs`: prepaid-first admission and
  settlement; fallback when prepaid cannot cover; untouched plan bucket;
  shortfall beyond both sources.
- Integration, `rust/tests/billing_payments.rs`: the member POST for each
  state, the acknowledgement refusal, the legacy route equivalence.
- Integration, `rust/tests/coordinator_publication.rs`: concurrency under both
  ceilings, one pool, and the rate-budget ceiling selection.
- Integration, `rust/tests/on_prem_budgets.rs` and
  `rust/tests/on_prem_plans.rs`: the plan and prepaid ceilings do not widen an
  existing rule or instance ceiling.
- Integration, `rust/tests/on_prem_admin_ui.rs`: read-only administrator
  visibility and refusal for a non-administrator.
- Integration, `rust/tests/on_prem_model_policy.rs`: a designated prepaid
  profile applies to a prepaid-funded request and overrides the member's own;
  clearing it restores the fallback; deleting a designated profile is refused.
- Migration, `rust/tests/database_compatibility.rs`: fresh and upgrade; the
  constraints refuse malformed rows.
- Restart: a burst admitted, the process stopped and started across its expiry,
  and the next admission ordered by `auto`.
- Guard: one writer for the preference; the acknowledgement is enforced
  server-side; the warning text is present in the rendered form; no preference
  field is rendered on another member's page.
- Tooling: `tests/tooling/test_plan_status_consistency.py` and
  `tests/tooling/test_config_surface_authority.py` stay green; no new
  configuration leaf is introduced by this milestone.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_plans -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib billing:: -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- `docs/payment-boundary.md`: the three states, the default, the acknowledgement,
  the presets, the lazy expiry, and the `402` that `plan_only` makes reachable.
- `docs/deployment.md`: how an operator sets the two ceiling sets so that a
  burst actually buys more concurrency, and what the member sees.
- `architecture/deep-dive-billing.md`: the order parameter, the snapshotted
  order, the settlement symmetry, and the derived overflow flag.
- `architecture/deep-dive-on-prem-user-access.md`: the two ceiling sources and
  the resolver.
- `docs/api-reference.md`: only if the `402` reason vocabulary gains a value;
  no shape change.
- `AGENTS.md` migration range, `CHANGELOG.md`, and the ADR list in
  `plans/registry.md`.

## 13. Acceptance criteria

- A member with both sources draws plan first by default and runs at the plan
  ceiling; when the plan is exhausted, later requests draw prepaid and run at
  the prepaid ceiling, which is the designated prepaid profile when one is set
  and the member's own profile otherwise.
- A member can invert the order for a chosen duration or until they change it
  back, after the acknowledgement, and the inversion is stored with its
  expiry.
- When the duration elapses, the next request is ordered by the default, with
  no scheduler and no manual step.
- A member who disables prepaid spending is refused with `402` at plan
  exhaustion while their prepaid balance is positive.
- The split record names the order in force, and the settlement posts exactly
  that order.
- With no preference stored, the instance behaves exactly as the baseline.

## 14. Stop conditions

- Stop if ADR-0016 is superseded or amended before implementation. This plan implements the record as accepted; a later record owns any change to it.
- Stop if the work needs a second concurrency pool, a per-source reservation
  count, or a change to the one-pool rule in ADR-0016 decision 5.
- Stop if the order cannot be snapshotted in the existing admission
  transaction, or if settlement cannot read it from the split.
- Stop if the predicted source requires more than one additional indexed read
  on the inference path, or if the measured cost is not bounded and recorded.
- Stop if the ceiling selection would change model authorization rather than
  only the rate ceilings.
- Stop if the member surface would let a member raise a ceiling, set a
  preference without the acknowledgement, or reach another member's rows.

## 15. Closure evidence required

- Focused and full serial results, labeled local or CI, and the
  no-default-features lint result.
- The split and settlement tables for both orders, with balances before and
  after.
- The four member states exercised end to end with a real session: default,
  `plan_only`, `prepaid_first` with a duration, and the expired state after
  the duration.
- The concurrency observation under two different ceilings, with the shared
  pool visible.
- The measured cost of the prediction read against the baseline.
- A statement of what the milestone does not claim: no per-source durable
  counters, no prepaid entitlement beyond the plan, no administrative write, no
  automatic selection.

## 16. Handoff notes

- Rust tests are serial; run the billing, publication, and migration targets
  before the workspace suite.
- `split_hold` stays pure. Do not read settings inside it.
- The order is decided once, in the admission transaction, and read from the
  split everywhere else. Do not re-derive it at settlement.
- The overflow boolean is derived. Do not add a second write path for it, and
  do not let the legacy route bypass the preference.
- Expiry is lazy. Do not add a task, a timer wheel, or a scheduled write.
- Two ceiling sources, one authorization. Keep model access out of the
  resolver.
- This plan is blocked on Milestone 12 only. ADR-0016 is accepted and in
  force; implement it as written rather than re-litigating the order.
