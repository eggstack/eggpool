# ADR-0016: Member-directed spend order and funding-source rate tiers

Status: accepted

Date: 2026-12-02

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13 and 14)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` decisions 1 and 2
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`

## Context

ADR-0015 decision 2 fixed the spend order: plan allowance first, then prepaid
balance when overflow is enabled for the account; the account toggle decides
whether that overflow exists at all. It also stated the boundary of that
toggle explicitly: it governs whether prepaid may cover a plan, never whether
an account may spend the balance it holds. That decision was written before
any downstream rate ceiling existed, so the order carried no consequence
beyond which bucket paid.

Two facts now change the question.

First, Milestone 12 of `plans/subsystems/public-deployment-roadmap.md` gives
each authorization profile rate ceilings - concurrent requests, requests per
minute, and requested tokens per second. Admission applies one ceiling set per
request, and the profile in force today is the one assignment the member
holds.

Second, the operator direction of 2026-12-02 is that prepaid balance carries
its own, usually higher, ceiling set. A member who holds both a plan and a
prepaid balance draws the plan first by default and therefore runs at the
plan's tighter tier. When plan allowance is exhausted, later requests draw
prepaid and should run at the higher tier. Beyond that default, the member
must be able to invert the order deliberately - spending the more expensive
prepaid source while plan allowance remains - to buy much higher concurrency
for a short, bursty working session.

The tree cannot express any of that today. `split_hold` in
`rust/src/billing/ledger.rs` takes `overflow_enabled` and always draws the
plan first; `billing_account_settings` holds one boolean;
`billing_reservation_splits` records the resulting amounts but not the order
that produced them; and the profile snapshot resolves a single profile per
member, with the plan's profile having displaced the member's own and the
displaced id kept in `user_plan_assignments.displaced_profile_id`.

Why now: Milestone 12 is planned and not implemented, so the ceiling plumbing
can be built once with two ceiling sources in view instead of being retrofitted
around one. The ledger itself is implemented and closed, so the split record
that this decision extends already exists.

## Decision drivers

- Honest money. A debit derives from the split record, so the order in force
  must be part of that record rather than recomputed later from mutable
  settings.
- Bounded member control. A member may choose the more expensive source, but
  only deliberately, only with the consequence stated in the request, and -
  when they ask for a burst - only for a bounded time.
- One authority per fact. The preference replaces the boolean as the authority
  for the spend order; the boolean becomes its legacy expression rather than a
  second competing control.
- No second infrastructure lane. The concurrency ceiling protects one shared
  upstream budget, so a burst must widen the member's ceiling instead of
  opening a parallel allowance that doubles the effective concurrency.
- No unmeasured hot-path cost. The ceiling for the two process-local rate
  buckets must be resolvable without a second admission transaction, a second
  connection, or a network call.

## Considered options

### Option A - Keep the fixed order and express bursts as a second plan

A member who wants more concurrency buys a plan whose profile carries a higher
ceiling, and the existing order does the rest.

Benefits: no change to ADR-0015, no new member preference, no new storage.
Costs: a plan is a granted dollar allowance, not a purchase of concurrency, so
the member would have to buy allowance they do not want in order to change a
rate. It also cannot help the member who already holds prepaid balance, which
is the case the direction names. Rejected on fit.

### Option B - Two credentials per member, one plan-backed and one prepaid-backed

The client chooses the source by choosing which credential it presents.

Benefits: the decision is explicit at call time with no stored preference.
Costs: it multiplies credentials and audit surface, pushes a billing decision
into every client integration, and still needs a ceiling per credential plus an
accounting model for a client that uses both concurrently. Rejected on blast
radius.

### Option C - A member preference over the snapshotted order, with the ceiling
following the source

The order becomes a small durable preference that admission reads and
snapshots, the split record stores the order it applied, and the ceiling set is
chosen by the funding source that the split produced.

Benefits: one new durable fact, one derived fact, and the existing snapshot
discipline is preserved; the default behavior is unchanged; bursts are bounded
by construction.
Costs: two ceiling sources must be resolved per request, and the member can
spend more money than necessary if the warning is weak.

Selected.

## Decision

### 1. The spend order is a member preference with three states

A per-account preference selects the order. It is read when a request is
admitted and snapshotted into that request's split record, exactly as the
tariff revision and the amounts already are. A later change never re-decides an
in-flight request.

- `auto` - plan allowance first, prepaid for the overflow when the account
  allows overflow. This is the default and today's behavior.
- `plan_only` - plan allowance first, and prepaid never covers a plan. An
  exhausted plan refuses the request instead of drawing balance. This is the
  existing overflow-off setting.
- `prepaid_first` - prepaid balance first, plan allowance as the fallback once
  prepaid cannot cover the hold. The order is inverted for the whole request,
  not for a part of it.

The preference is the authority when it is present. The existing
`overflow_enabled` boolean stops being a second control and becomes the legacy
expression of `auto` and `plan_only` for rows written before this decision; a
missing preference reads as `auto`.

### 2. Prepaid-first is time-bounded

`prepaid_first` carries an optional absolute expiry. A request admitted after
the expiry is ordered by `auto`; a request admitted before it keeps the order
it snapshotted. Expiry is evaluated lazily from the stored timestamp, so no
scheduler, timer task, or background write is introduced, and a process that
was stopped across the expiry resumes in the right state.

No expiry means the preference holds until the member changes it. The stored
form is an absolute UTC timestamp; the preset durations a member sees are a
presentation concern and never stored as a relative value.

### 3. Rate ceilings follow the funding source; model authorization does not

Two ceiling sets can apply to one member: the plan profile's, and the prepaid
set. The prepaid set is the profile an administrator designates as the prepaid
tier. When none is designated it is the member's own profile: the assignment the
plan displaced, or the member's assignment when no plan exists, or the default
member profile. A designated tier gives the operator one setting for the prepaid
concurrency model instead of one per member.

- A request funded by plan allowance uses the plan profile's ceilings.
- A request funded by prepaid balance uses the designated prepaid profile's
  ceilings, or the member's own when none is designated.
- A request with no funding source - an explicitly free model at a zero hold -
  uses the same set a prepaid-funded request would use.
- A request whose hold is covered by both sources, because the plan's remaining
  allowance is smaller than the hold, uses the plan ceilings. The plan is still
  being consumed, and the stricter of the two ceilings is the safe choice.

Model authorization does not move with the source. The set of models a member
may call remains the entitlement in force, which is the plan's profile while a
plan is assigned. Choosing prepaid-first buys a rate, never access to a model
the member is not entitled to.

### 4. The price acknowledgement is required and recorded

Setting `prepaid_first` requires an explicit acknowledgement that prepaid is
charged at the API price while plan allowance is a discounted grant, so the
same work may cost the member more. The requirement is enforced by the server,
not by the form alone, and the acknowledgement instant is stored beside the
preference. An unacknowledged `prepaid_first` is not a valid state.

### 5. One concurrency pool, with the arriving request's ceiling

A member has one pool of active reservations. The ceiling applied to an
arriving request is the ceiling of the source it will draw on; the count it is
compared against is every active reservation the member holds, whatever funded
them.

This is deliberate. Two independent pools would let a member run the plan's
ceiling and the prepaid ceiling at the same time, which protects the upstream
less than the tighter of the two. The consequence is stated rather than
hidden: during a prepaid burst, a request that would be plan-funded can wait
for capacity that prepaid-funded requests are holding.

### 6. The source is predicted for rate buckets and decided for money

Requests per minute and requested tokens per second are enforced from
process-local buckets checked before the request body is read. The funding
source is not known there - the authoritative split happens in the admission
transaction - so admission resolves a predicted source from one indexed read of
the preference and the two cached balances, and uses it to pick the ceiling for
those two buckets.

Money is never predicted. The split remains authoritative for what is held and
posted, and the concurrency ceiling is re-evaluated inside the admission
transaction against the split that transaction produced. A disagreement
between the prediction and the split can therefore mis-tier one request's
minute or second budget; it can never mis-charge a request or admit one beyond
the concurrency ceiling the split implies.

## Recorded assumptions

Five engineering defaults are recorded with this decision so that revising one
is an ordinary correction rather than an apparent rewrite. A later ADR or an
implementation plan may change any of them without reopening this one:

- one concurrency pool per member, as in decision 5, rather than one pool per
  source;
- the prediction is one indexed read performed only when allowance accounting
  is enabled, and its cost is measured before it is accepted;
- burst durations are presets in the interface (five, fifteen, thirty, and
  sixty minutes, a custom duration, and no expiry), while the stored value is
  always an absolute timestamp;
- an administrator can read a member's preference for support purposes and
  cannot write it; an administrative override is a separate decision;
- the designated prepaid tier is instance-wide, held beside the default member
  profile, and is a pointer to an existing profile rather than a new kind of
  policy object.

## Consequences

### Positive

- A member can buy concurrency for a short burst without a second account, a
  second credential, or a second billing relationship.
- The default stays the cheapest order, so a member who touches nothing is not
  exposed to the higher price.
- The money record stays exact: the order in force is stored with the split it
  produced, so a dispute is answered from one row.
- Existing accounts and the existing overflow setting keep their meaning, so
  the change is inert for anyone who never opens the new control.
- The two ceiling sources reuse the profile machinery Milestone 12 introduces
  rather than inventing a parallel rate model.

### Negative

- A member can pay more for the same work. The mitigation is the required
  acknowledgement, the visible warning, and a bounded default duration, not a
  guarantee that the member reads it.
- Admission resolves two ceiling sources per request and performs one
  additional indexed read when accounting is enabled; both are measurable costs
  on a hot path this repository treats as evidence-gated.
- The minute and second rate budgets can be charged against the predicted
  ceiling for one request around a boundary. The concurrency ceiling and every
  monetary fact are exact.
- A plan-funded request can queue behind prepaid-funded requests during a burst,
  which is a visible behavior change for a member who expected the plan lane to
  be independent.
- The spend order becomes a new durable fact with its own lifecycle, audit, and
  expiry semantics.

### Neutral or deferred

- Prepaid access to models outside the assigned plan's entitlement is out of
  scope. Prepaid buys a rate, not an entitlement.
- A per-source prepaid discount, a per-plan prepaid multiplier, and an
  administrative override of a member's preference are deferred.
- Durable counters for the two rate buckets remain deferred; the preference
  changes which process-local ceiling applies, not whether the counters are
  durable.
- Automatic tier selection by any signal other than the funding source - a
  time of day, a queue depth, an upstream health fact - is explicitly not
  introduced.

## Compatibility and migration

Storage is additive: two nullable columns on `billing_account_settings` and one
recorded order on `billing_reservation_splits`, arriving in one append-only
migration with its checksum entry and the manifest count moved with it. No
existing row is rewritten, and a missing preference reads as the current
behavior.

The existing member overflow route keeps working and writes the preference in
its two legacy states, so a client or a bookmark does not break. Its control is
superseded in the interface by the three-state choice, and a guard keeps it from
becoming a second writer of the same fact.

No public request or response shape changes. A `402` refusal keeps its status
and its typed reason; under `plan_only` it becomes reachable while a prepaid
balance is still positive, which is the point of that state and must be
documented for operators.

## Security and reliability implications

- **The preference is a member self-service write.** It requires an
  authenticated session, the existing CSRF discipline, and an audit row. It
  needs no administrative fence because it acts only on the caller's own
  account, and it grants no authority: a member cannot raise a ceiling, only
  select which of their own ceilings applies.
- **The acknowledgement is server-enforced.** A request that sets
  `prepaid_first` without it is refused, and the stored instant is what makes a
  later dispute answerable.
- **No secret, no new credential, no network call.** The preference carries no
  payment data, and the admission path gains no outbound request.
- **Contention.** The order and the amounts are decided in the same admission
  transaction that already serializes admission, so two concurrent requests
  cannot jointly overdraw either bucket or disagree about the order.
- **Cancellation and restart.** A cancelled request releases its hold and posts
  nothing; an expiry that passes during a restart is observed on the next
  admission with no recovery step, because expiry is evaluated from a stored
  timestamp.
- **Abuse.** A member cannot use the preference to escape a ceiling: the
  prepaid ceiling is operator-set, and the preference only chooses between two
  operator-set ceilings.

## Verification

An implementation conforms when:

- with no preference set, every request is ordered and tiered exactly as it is
  today, and the existing overflow tests pass unchanged;
- `auto` draws plan allowance first and prepaid only for the overflow;
- `plan_only` refuses with `402` when the plan is exhausted even though the
  prepaid balance is positive, and posts nothing;
- `prepaid_first` draws prepaid first while plan allowance remains, leaves the
  plan bucket untouched, and falls back to plan allowance when prepaid cannot
  cover the hold;
- a request admitted before an expiry keeps its snapshotted order, and one
  admitted after it is ordered by `auto`, with no scheduled task involved;
- the stored split names the order in force, and a settlement posts exactly
  that split;
- two members whose plan and prepaid ceilings differ observe the ceiling of the
  source their request drew on, and the plan-funded ceiling still refuses a
  request while prepaid-funded requests are active;
- a request for an explicitly free model uses the member's own ceiling and
  draws on neither bucket;
- a `prepaid_first` write without the acknowledgement is refused and writes
  nothing;
- no ceiling, preference, or acknowledgement appears in a log, a diagnostic, an
  export, or another member's page.

## Supersession

This record supersedes exactly one decision of ADR-0015: the fixed order in
decision 2, and its accompanying clause that the toggle governs whether prepaid
may cover a plan and never whether an account may spend the balance it holds.
Under this record the member may invert the order, and the toggle therefore
does decide which source is spent while a plan grant remains.

Every other decision of ADR-0015 remains in force as written: the double-entry
ledger, idempotency by source, the non-negative prepaid floor, the
snapshotted split, the grant as a discount rather than money, the payment
boundary and its three interfaces, and the legal posture of prepaid credit.
ADR-0015 stays accepted; this record narrows one of its clauses rather than
replacing it, so the earlier record is not marked superseded.

If the maintainer later wants the spend order to be an end-state invariant
rather than a decision record, that is a separate amendment to
`plans/000-long-term-specification.md`; this ADR does not amend the
specification.
