# ADR-0015: Prepaid balance, plan allowance, and the operator payment boundary

Status: accepted

Date: 2026-12-02

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 14: billable usage is settlement evidence, never an estimate)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  decisions 3, 4, 5, and 7
- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`

## Context

M007 shipped the settlement boundary: one immutable record per completed
`public-paid` request, priced at the tariff revision captured when that request
was admitted, delivered asynchronously to an operator-configured endpoint under
the settlement id as an idempotency key. That contract is correct, and it is
implemented and closed. It is also, deliberately, an *audit and reconciliation*
boundary rather than a *payment* boundary.

The commercial model the product now needs is different from per-request
charging, and three measured facts make per-request charging unusable:

- **Precision.** A settlement amount is integer microdollars. The paid
  evidence records 15 microdollars for a one-token request — $0.000015. Stripe
  settles in integer minor units, so a cent is 10,000 microdollars. Almost
  every individual request is unrepresentable at the payment rail.
- **Volume and cost.** A per-request charge would put one payment object behind
  every completion, with a fixed fee on each. The arithmetic fails long before
  the operational surface does.
- **Determinism.** A charge would become a function of provider-reported usage
  at the rail. It must instead be a function of an internal record that is
  already computed, pinned to a tariff revision, and immutable.

The product direction of 2026-12-02 settles the shape. An account may hold a
**prepaid balance**, drawn down at the API price EggPool already tracks, and may
hold a **plan allowance**: an admin-set dollar grant, for example a $20 plan
that yields $40 of list-price usage. Both may exist at once. Plan allowance is
consumed first and prepaid balance absorbs the overflow, unless the user turns
that overflow off. Payments therefore happen in round dollar amounts Stripe can
represent — a recurring plan in the $10–$50 range, and a prepaid top-up with a
default amount the user may change up to an admin ceiling. A top-up may also be
triggered automatically when the balance falls below a threshold.

Neither concept exists in the tree. `user_budget_rules` carries
`max_microdollars` per window and `user_budget_usage` accumulates
`cost_microdollars` per window; both are **flows** (a rate limit) and neither
is a **stock** (a balance). A grep for a balance concept across
`rust/src/billing`, `rust/src/commercial_plan.rs`, and
`rust/src/user_budget.rs` returns nothing.

Stripe cannot supply the balance either. Its own documentation is explicit
that a customer cash balance is a reconciliation layer: "You can't add funds to
the customer cash balance directly. This isn't a balance that customers can top
up and is only there as a reconciliation layer—it's not a digital wallet or
e-money" (`docs.stripe.com/payments/customer-balance`). Invoice credit balance
and billing credit grants are likewise scoped to invoices, not to a customer
wallet. The balance must therefore be EggPool's own record.

Finally, the operator direction of 2026-12-02 fixes who holds the payment
credential: **not EggPool**. The operator's billing service talks to the
payment processor; EggPool keeps the ledger.

## Decision drivers

- Keep the billable fact honest. A debit derives from the immutable settlement
  amount, never from telemetry, an estimate, or a plan's display price.
- Keep every micro transaction internal and integer. No floating point, no
  per-request payment object, no rounding drift.
- Keep payment instruments, cardholder data, and processor credentials out of
  EggPool entirely, which ADR-0013 decision 4 and ADR-0014 decision 6 already
  require.
- Let a request be refused for lack of funds *before* it is admitted, using the
  reservation machinery that already exists, without a network call on the
  request path.
- Make the plan/prepaid split deterministic: a toggle changed mid-flight must
  not produce an ambiguous charge.
- Stay bounded and auditable: every balance movement names its source, and a
  replay cannot post twice.

## Considered options

### Option A — Charge the payment processor per completed request

The settlement record is already the unit of charge, so it could be pushed to
the processor as an invoice item or a meter event.

Benefits: one less internal concept. Costs: microdollar amounts are not
representable in cents, so requests would have to be batched or rounded; a
fixed fee lands on every request; the charge becomes a function of provider
usage at the rail rather than of an internal immutable record; and a retried
delivery would need processor-side aggregation to avoid thousands of objects.
Rejected on precision, cost, and determinism.

### Option B — EggPool holds the payment-processor credential and bills directly

Benefits: one product, one deployment, no second service. Costs: EggPool would
own a processor SDK or a second HTTP client, an inbound unauthenticated webhook
surface that must be signature-verified and replay-protected, and a credential
that its own specification forbids it to hold. It also puts the merchant's
identity, tax posture, and dunning behaviour inside a self-hosted binary.
Rejected by direction; it would also need a client-ownership exception.

### Option C — EggPool owns the ledger; the operator's billing service owns the processor

Benefits: the balance is a local, auditable, integer record; the processor sees
only round-dollar subscriptions and top-ups; EggPool holds no instrument, no
cardholder datum, and no processor credential; a self-hosted instance that sells
nothing runs none of it. Costs: the operator must run one small billing service,
and the boundary between the two is a new contract that this ADR has to define
precisely.

Selected.

## Decision

### 1. The balance is a double-entry ledger, not a mutable column

A **posting** is one signed integer movement of microdollars against one
balance bucket. Balances are derived from postings; a cached balance per bucket
exists for the admission read path and MUST equal `SUM(amount)` on
reconciliation.

Buckets:

- `plan_allowance` — a granted usage right, scoped to one billing period and
  expiring with it.
- `prepaid` — purchased service credit with no period scope.

They are separate buckets because they have different expiry semantics.
Postings carry a kind: `grant`, `topup`, `usage`, `expiry`, `refund`,
`chargeback`, or `adjustment`.

Three invariants are mandatory and must be structurally enforced:

- **Idempotency by source.** A posting names its `source_kind` and
  `source_id`, and that pair is unique. For usage the source is the settlement
  record; for a payment it is the operator's payment reference. A replayed
  settlement or a repeated credit grant posts nothing the second time.
- **Non-negative prepaid.** A prepaid balance never goes below zero except
  through an audited administrative adjustment. `plan_allowance` never goes
  below zero at all.
- **Integer microdollars only.** No float participates in a balance, a debit,
  or a grant.

Every posting is auditable and immutable. A correction is a new posting, never
an edit.

### 2. Spend order is deterministic and snapshotted at admission

The order is fixed: **plan allowance first, then prepaid balance when overflow
is enabled for that account.** The account toggle disables overflow, in which
case an exhausted plan allowance refuses the request instead of drawing on the
prepaid balance.

The three account shapes reduce to that one order, and none of them is a
special case:

- **Plan only.** Prepaid is zero and the plan is the sole source. The toggle
  has no effect, because there is no overflow to disable.
- **Prepaid only.** There is no plan grant, so prepaid is drawn from the
  start. The toggle has no effect here either: it governs whether prepaid may
  cover a *plan*, never whether an account may spend the balance it holds.
- **Both.** Plan first, prepaid for the overflow, with the toggle deciding
  whether that overflow exists at all.

The split MUST be captured **at admission**, not recomputed at finalization,
for the same reason M007 captures the tariff revision there: the toggle and the
balances can change while a request is in flight, and a charge computed from two
different moments has no defensible answer. The reservation that already holds
`held_microdollars` per request gains the split it was held against, and
finalization posts exactly that split from the settlement amount.

Insufficient funds is a refusal at admission, not a partial request and not a
silent downgrade: the inference surface answers `402` with a typed reason and a
machine-readable top-up hint, so a client can send the user somewhere useful.

Where the held amount and the settled amount differ, the settled amount is
authoritative. A shortfall within the reserved bucket is absorbed there; a
shortfall beyond it may draw prepaid only when overflow is enabled, and never
below zero. A request whose actual cost exceeds both is an invariant failure
that is recorded, not a negative balance.

### 3. A plan allowance is a granted usage right with a discount, not a liability

A plan product carries a round-dollar price and an **admin-set period grant**.
The grant is the authoritative number: it is the dollar quota the admin
decided, and every posting cites it. The price is only what the payment rail
charges, and the two are stored separately so that neither can be inferred
from the other.

An admin may express the grant as a multiple of the price instead of an
absolute amount, in which case the stored grant is
`price_microdollars * multiplier_bps / 10000` with integer arithmetic: a $20
plan at 20000 bps grants $40 of list-price usage. That resolution happens
once, when the plan is defined, and the resulting microdollar grant is frozen
into the period grant it issues, so correcting a plan's price later cannot
silently rewrite a grant already granted.

Both forms are necessary. A multiplier cannot express any grant on a plan
whose price is zero, and an absolute quota is the only way to state the
number an admin actually chose. The multiplier remains the convenient form
for a plan that is sold at a round price with a deliberate uplift.

- **The period is authoritative from the payment rail.** The grant is scoped to
  the period the payment processor reports for that subscription, stored with
  the grant. It is never derived from a local calendar month, because a local
  month and a paid period are not the same interval.
- **No rollover by default.** An optional cap of one period is permitted; an
  uncapped rollover turns a subscription into an accumulating liability.
- **Mid-cycle changes take effect at the next period.** Prorating a grant to
  match a prorated charge is a second arithmetic with its own rounding, and it
  is deferred. A change requested mid-cycle is recorded and applied at the
  boundary.
- **The multiplier is a discount, not money.** A $20 plan granting $40 of usage
  creates $20 of deferred revenue and a $40 usage right. Revenue recognition
  must therefore credit `consumed / multiplier`, not `consumed`; booking the
  full list value against a $20 receipt overstates revenue. The operator's
  accounting treatment is the operator's, but the software must expose the
  grant, the price, and the consumed amount separately so that treatment is
  possible.
- **The grant needs a margin view.** The grant is list-equivalent; wholesale
  cost is the tariff. A multiplier above the list-to-wholesale ratio loses
  money on every token. The administration surface must be able to show grant
  value against tariff cost for the models a plan authorizes.

### 4. The payment boundary: the operator holds the processor, EggPool holds the ledger

EggPool never holds a processor credential, a card field, or a customer payment
instrument. The boundary consists of three interfaces, and nothing else:

- **Checkout, outbound as a redirect.** EggPool issues a short-lived signed
  link carrying the account, the purpose (plan or top-up), and the amount, and
  the browser is sent to the operator's billing service. No EggPool HTTP client
  is added for this: the browser is the transport, and the signature is what
  makes the parameters trustworthy.
- **Credit grant, inbound and authenticated.** The operator's service confirms a
  payment by calling an EggPool endpoint that is authenticated with a
  configuration secret, idempotent on the operator's payment reference, bounded
  in size, and audited. It grants prepaid credit, or opens a plan period with
  its grant, and it never accepts an amount that the operator's own reference
  cannot justify.
- **Auto top-up, outbound as a bounded request event.** When a posting leaves the
  prepaid balance below the account threshold, EggPool enqueues a top-up
  request carrying a deterministic idempotency key. The operator's service
  performs the off-session charge and confirms it through the credit-grant
  interface. Delivery of that request reuses the existing bounded, retried,
  outbox-style delivery machinery rather than adding a second scheduler.

Consequences that must be enforced at the interface:

- **A top-up credits only on the operator's confirmation.** A redirect return, a
  browser callback, or a client claim is never evidence of payment.
- **Amounts are validated against the account's own configuration**: the default
  top-up amount, the user's chosen amount, and the admin ceiling. An amount
  outside those bounds is refused before any link is signed and again when a
  grant arrives.
- **Saving a payment method for unscheduled charges requires explicit consent**
  and recorded terms. The processor's own compliance guidance requires the
  customer's agreement to on-behalf-of charges, the anticipated timing and
  frequency including unscheduled top-ups, how the amount is determined, and the
  cancellation policy, with a record kept of that agreement. EggPool stores the
  consent fact and the terms version; the operator stores the instrument.
- **A failed off-session charge disables auto top-up and notifies.** It never
  retries in a loop, and it never re-enables itself.

### 5. Scope: allowance accounting is configuration, settlement delivery stays as it is

The ledger is enabled by configuration and is not a property of the deployment
profile. Any instance that prices a request may keep balances for its accounts.

This widens exactly one gate: the **admission price snapshot** currently runs
only under `public-paid`, so a request under another profile carries no tariff
revision and can produce no priced fact. It must also run whenever allowance
accounting is enabled, or an invited account could never be debited.

It changes nothing about ADR-0014's contract. A **settlement record** remains
what ADR-0014 decision 1 defines — an immutable `public-paid` record delivered
to the operator's endpoint under contract 1 — and the delivery machinery,
classification, retry bounds, and idempotency key stay exactly as closed in M007.
The ledger posting and the settlement record are two views of the same
completed request, both keyed to it: the posting is authoritative for balances,
the settlement is authoritative for the audit trail the operator receives.

### 6. EggPool still computes no tax, issues no invoice, and performs no rail refund

ADR-0014 decision 6 stands: EggPool owns the record, the tariff snapshot, the
attempt state, and the export; the operator owns the endpoint, its credentials,
and its storage; tax, invoicing, and payment refunds remain the operator's
duties.

What this ADR adds is narrower than it looks. EggPool performs **internal
postings** on its own ledger, including the clawback that follows a chargeback
and an audited administrative adjustment. Those are EggPool's own records about
service credit it granted. They are not refunds at the payment rail, not credit
notes, and not tax adjustments, and none of them issues money: a clawback
reduces a future usage right, and where it would drive a prepaid balance
negative it becomes a recorded receivable rather than a silent negative balance.

### 7. Prepaid balance is service credit, and the software must make that true

Prepaid balance is non-transferable service credit, has no cash value, cannot be
paid out, and expires only by a configured policy that the administration
surface states. Whether selling prepaid credit makes an operator a money
transmitter, an e-money issuer, or subject to unclaimed-property rules is the
operator's legal question and is not something software can settle. The
software's obligation is to make the safe posture available and visible:
non-transferable, no payout path, an expiry policy, a complete audit trail, and
no way to represent a balance as a deposit account.

### Recorded assumptions

Four clauses in the decisions above are engineering defaults recorded with
this decision. They were not stated in the 2026-12-02 direction, and they are
listed here so that revising one is an ordinary correction rather than an
apparent rewrite of an accepted record. A later ADR may change any of them
without reopening this one:

- no rollover by default, with an optional single-period cap (decision 3);
- a mid-cycle plan change takes effect at the next period instead of being
  prorated (decision 3);
- prepaid never goes below zero except through an audited adjustment, and a
  clawback that would breach that becomes a recorded receivable rather than a
  negative balance (decisions 1 and 6);
- a top-up request is idempotent per threshold crossing, and a failed
  off-session charge disables auto top-up and does not retry (decision 4).

## Consequences

### Positive

- Payments land in round dollars at low frequency, where the processor's
  precision, fees, and reporting actually work.
- Every micro transaction is an integer posting against an immutable record, so
  usage accounting is exact and auditable end to end.
- EggPool holds no instrument, no cardholder datum, and no processor
  credential, which keeps ADR-0013 decision 4 and ADR-0014 decision 6 intact.
- A self-hosted instance that sells nothing runs none of this: no ledger rows,
  no payment surface, no outbound request.
- The refusal path is honest and early: insufficient funds is a `402` at
  admission, not a failed charge after the tokens were spent.
- The plan/prepaid split is deterministic because it is snapshotted, so the
  overflow toggle cannot race a request.

### Negative

- The operator must run one small billing service and keep its credential; an
  operator who wanted a single binary now has two components for paid service.
- Two balance buckets, a toggle, a grant period, and a consent record are real
  state. More of the failure surface moves into the ledger.
- A chargeback can create a recorded receivable, which is a concept the software
  must display honestly rather than hide.
- Revenue recognition is now an operator-visible correctness concern, because a
  discounted grant is easy to book as full-value revenue.
- Proration on a mid-cycle plan change is deferred, so the product must refuse
  or defer that action rather than silently approximate it.

### Neutral or deferred

- Rollover, grant proration, plan upgrade/downgrade mid-cycle, and multi-currency
  are deferred. Contract 1 remains USD microdollars.
- Tax, invoicing, dunning content, and rail refunds remain the operator's.
- Whether prepaid credit may expire, and over what period, is a configuration
  and legal decision rather than an architectural one.
- A second payment processor is a receiver-side change on the operator's side;
  nothing in EggPool names one.

## Compatibility and migration

Storage is additive and append-only: ledger accounts, postings, plan grants,
consent records, and the request-level split columns arrive through one
migration with its checksum entry and the manifest count moved with it. No
existing table changes shape, no row is rewritten, and every head assertion
moves in the same commit.

An installation with allowance accounting disabled is unchanged: no posting is
written, no link is signed, and the admission snapshot keeps its present gate.
An existing `public-paid` installation keeps settlement delivery exactly as it
is; the ledger begins empty and only fills from requests admitted after the
feature is enabled, so no historical request is retroactively debited.

Configuration is additive and inert when absent, and every new leaf is
restart-required in the `[public_site]` style unless it is read per request from
a stored override.

The credit-grant interface is a new authenticated write surface, so it is
versioned like the settlement contract: an unknown field is ignored, and a
breaking change needs a new version rather than an in-place edit.

## Security and reliability implications

- **The grant interface is the only new write surface and it must be fenced
  four ways**: bearer authentication against a configuration secret; idempotency
  on the operator's payment reference; a bounded body, amount, and rate; and an
  audit row per accepted grant. A grant that cannot be tied to a reference is
  refused.
- **No secret in storage.** The interface secret and the link-signing key are
  configuration secrets held as `SecretString`, never written to SQLite, never
  logged, never rendered.
- **Signed links are short-lived and single-purpose.** A link names one
  account, one purpose, and one amount, and carries an expiry; a replayed or
  edited link is refused.
- **The request path gains no network call and no new lock.** Admission reads
  balances from the same SQLite gate it already uses, and the split is written
  in the existing reservation.
- **Every posting is idempotent by source**, so a replayed settlement, a
  duplicated webhook, or an operator retry cannot double-debit or double-credit.
- **Contention.** Two concurrent requests against a nearly exhausted balance
  must not jointly overdraw it: the hold is taken in the admission transaction
  that already serializes admission, and finalization posts the snapshotted
  split.
- **A burst of low-balance events must not produce a burst of top-ups**: the
  request is idempotent per account and period, and is rate-limited per day.
- **Cancellation and restart.** A cancelled request releases its hold and posts
  nothing. An interrupted finalization leaves the reservation recoverable by the
  existing reconciliation path, and postings are replayed from their source.
- **The ledger is bounded.** The reconciliation query is an indexed aggregate.
  The overview is a bounded page, and the export is bounded and clamped like the
  existing audit and settlement exports.

## Verification

An implementation conforms when:

- a completed request debits plan allowance first and prepaid second, and the
  stored split equals the sum that was posted;
- with overflow disabled, an exhausted plan refuses at admission with a typed
  `402` and posts nothing;
- a replayed settlement or a repeated grant writes no second posting;
- a balance equals the sum of its postings after any sequence of grants,
  top-ups, usage, expiry, and adjustments;
- no float participates, and a grant of $20 at 20000 bps produces exactly
  40,000,000 microdollars;
- a plan period grants once per period and expires unused allowance according to
  the configured policy;
- a redirect return credits nothing without the operator's confirmation;
- a grant with an out-of-bounds amount, a missing reference, or a bad bearer
  token is refused and audited;
- a balance below the threshold enqueues exactly one top-up request per period
  and re-enqueues none while one is outstanding;
- an installation with allowance accounting disabled writes no posting and
  keeps the settlement path exactly as closed;
- no secret appears in a row, a log, a diagnostic, an export, or a page.

## Supersession

None. This ADR does not rewrite ADR-0014, which stays accepted and in force for
the settlement record and its delivery contract. It constrains two of that
record's clauses and records the constraint here, because an accepted ADR is
immutable:

- **Decision 1's profile scope** is unchanged for settlement *records*, which
  remain `public-paid` only. The *admission price snapshot* that feeds the
  ledger is gated by allowance accounting as well, so a non-paid profile with
  balances enabled still produces a priced request.
- **Decision 6's "no refund or proration"** continues to mean no rail refund, no
  credit note, and no invoice proration. Internal ledger postings, including a
  chargeback clawback and an audited administrative adjustment, are EggPool's
  own records about service credit and are not refunds of money.

If the maintainer later wants balance accounting to be an end-state invariant
rather than a decision record, that is a separate amendment to
`plans/000-long-term-specification.md`; this ADR does not amend the
specification, and invariant 14 and the §6 non-goals continue to hold as
written.
