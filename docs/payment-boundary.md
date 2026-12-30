# The Payment Boundary

Status: describes the operator payment boundary accepted in
[ADR-0015](../plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md).
Deployment switches for it are in [Deployment](deployment.md).

EggPool is not a payment processor. It never learns a card number, never talks
to a processor, and never treats a browser redirect as money. This page is the
contract an operator implements on the other side: a service that takes
payment however it likes and then **confirms the credit** to EggPool over an
authenticated machine route.

## What EggPool never holds

| Never | Why it matters |
|---|---|
| A payment instrument, token, or cardholder datum | There is no column, no route parameter, and no export field for one, so no breach can disclose one. |
| A processor credential or SDK | No dependency, no outbound call to a processor, no webhook parser. The only payment-adjacent peer is the operator's own service. |
| A card form or hosted payment page | The browser leaves for the operator's URL. EggPool never sees the payment leg. |
| Evidence of payment from a redirect | A return trip through a browser is a claim, not a fact. Only the authenticated confirmation credits anything. |

## How money becomes balance

A balance is the sum of immutable ledger postings in one of two buckets:
`plan_allowance`, the frozen grant of the member's current plan period, and
`prepaid`, service credit the account holds. Money enters a bucket through one
of exactly two doors:

1. **A plan grant.** An administrator opens a plan period at
   `/admin/billing/grant`, or the operator's service confirms a plan payment on
   the credit route. Either way one immutable `grant` posting credits the plan
   bucket with the plan's frozen quota, not the amount the rail happened to
   charge.
2. **A top-up.** An administrator adjusts a balance, or the operator's service
   confirms a top-up payment, which credits the prepaid bucket.

Nothing else credits. A top-up request that EggPool sends to the operator is an
outbound ask; its delivery is not a credit. Settlement debits, period expiry,
refunds, chargebacks, and adjustments are the only other posting kinds. Replay
identity is scoped by account and purpose: the same operator reference used by
two accounts is independent, and a top-up and a plan grant remain distinct
purposes within one account. Ledger postings are idempotent on account, source,
bucket, and kind, so a replay in the same account and purpose posts nothing.

## Member spend order

The member billing page at `/my-account` lets a member choose how plan allowance
and prepaid balance are used for a new request:

- `auto` is the default: use plan allowance first, then prepaid for a remaining
  hold.
- `plan_only` uses plan allowance only. When the plan is exhausted, EggPool
  returns `402 insufficient_balance` even if the prepaid balance is positive;
  the choice explicitly prevents that prepaid balance from funding the request.
- `prepaid_first` uses prepaid first and falls back to plan allowance. The
  member must acknowledge the price warning before saving it: prepaid is charged
  at the API price while plan allowance is a discounted grant, so the same work
  may cost more.

A prepaid-first choice can last until the member changes it, or use a 5, 15, 30,
or 60 minute preset or a custom duration from 1 through 1440 minutes. Expiry is
lazy: admission compares the stored expiry, with no scheduler or background
write. After it passes, new requests use the plan-first order; a request admitted
before expiry keeps its order through settlement. Settlement applies the order
snapshotted with the request's funding split. See the
[Billing settlement deep dive](../architecture/deep-dive-billing.md) for ledger
allocation and settlement mechanics.

A request's reservation split can settle while it is still active. A
missing/unknown, released, or settled split is not settled and writes no ledger
usage posting. The admission TTL only stops an expired active split from holding
funds at admission; settlement or recovery arriving after that still debits the
request's usage and marks the split settled.

## Configuration

The boundary is inert without `[payments]`: no route is mounted, no link is
signed, and no top-up is delivered.

```toml
[billing]
allowance_accounting = true

[payments]
checkout_base_url = "https://billing.example.com/checkout"
signing_key_env = "EGGPOOL_PAYMENTS_SIGNING_KEY"
grant_token_env = "EGGPOOL_PAYMENTS_GRANT_TOKEN"
topup_url = "https://billing.example.com/topup"
default_amount_microdollars = 20000000
max_amount_microdollars = 50000000
auto_topup_threshold_microdollars = 5000000
```

| Key | Bound |
|---|---|
| `checkout_base_url` | Absolute URL the browser is sent to. `https`, or `http` only for a loopback host. No query, no fragment, no userinfo. At most 2048 bytes. Requires a signing key. |
| `signing_key`, `signing_key_env` | Exactly one. The HMAC key for the checkout link and the top-up body. Held as a configuration secret: never in SQLite, never exported, never logged, never printed. |
| `grant_token`, `grant_token_env` | Exactly one. The bearer credential the operator's service presents. Compared in constant time. Absent means the credit route is not mounted at all. |
| `topup_url` | Where an automatic top-up request is delivered. Same URL rules. Requires a signing key. |
| three amount keys | Integer microdollars, `1000000` is one dollar, and every value must be whole dollars. The default must be positive, the ceiling at least the default, and the threshold between zero and the ceiling. The ceiling bounds a typed amount and rejects an inbound confirmation above it. |

Every leaf is restart-required. Amounts are money in integer microdollars and
no floating-point value is parsed, stored, or multiplied anywhere in the path.
`eggpool check-config` prints one `Accounting:` line and one `Payments:` line
that name which of the three interfaces resolved and nothing else: no URL, no
amount, no credential.

## The inbound credit confirmation

`POST /payments/credit` is the only route in the tree whose caller is an
external service rather than a browser session, an agent credential, or the
shared inference key. The router mounts it only when a grant credential is
configured, and the handler authorizes the request itself, so the path is not
part of the unauthenticated public surface and stays unmounted otherwise.

```json
{
  "reference": "pay_2f9c",
  "account_id": "0f6c1d0a4f3f4d2e",
  "amount_microdollars": 20000000,
  "purpose": "topup",
  "plan_id": null,
  "period_start": null,
  "period_end": null
}
```

The body is capped at 4 KiB before it is parsed, unknown fields are denied, and
every refusal names a category without echoing a field.

| Field | Rule |
|---|---|
| `reference` | The operator's own payment reference, scoped by `account_id` and `purpose`: the same reference and amount in that scope is a successful no-op, and the same reference with another amount in that scope is a `409` that posts nothing. The same reference on another account or for another purpose is independent. |
| `account_id` | An existing opaque account id. An unknown account is refused; nothing is created. |
| `amount_microdollars` | Positive whole dollars, at most `max_amount_microdollars`. |
| `purpose` | `topup` credits the prepaid bucket. `plan` opens a plan period and requires `plan_id` plus the period the rail reports. These are distinct replay purposes within an account. |
| `plan_id`, `period_start`, `period_end` | Required for `plan`, absent for `topup`. The period comes from the rail, never from a local calendar assumption. |

| Answer | Meaning |
|---|---|
| `200` `{"status":"applied","period_id":...,"credited_microdollars":...}` | One posting was written. A `topup` answers `period_id: null`. |
| `200` `{"status":"replayed"}` | That reference is already this amount. Nothing was written. |
| `401` | The credential is missing or wrong. One `payment_grant_rejected` security event is recorded with the `operator_service` principal. |
| `400` | The body is malformed, the account is unknown, the purpose is unknown, or the amount is out of bounds. |
| `409` | The reference was already credited for a different amount. |

## The signed checkout redirect

A member who chooses a plan or an amount is redirected to the operator's
`checkout_base_url` with a signed query. The canonical string is
version-prefixed so a later field order cannot be confused with this one:

```text
v1|account_id|purpose|plan_id|amount_microdollars|issued_at|expires_at
```

The signature is `HMAC-SHA256(signing_key, canonical)` as lowercase hex and
travels as a query parameter beside the fields it covers. The query carries
`account`, `purpose`, `plan`, `amount`, `issued`, `expires`, and `sig`; the
values are percent-encoded and `sig` is the digest. The rule the operator's
service implements is `verify_checkout` in
`rust/src/billing/payments.rs`: the link is valid only when `expires_at` is
after `issued_at`, the lifetime is at most 15 minutes, the link has not
expired, the amount is not negative, and the signature matches. EggPool never
receives a return leg and never verifies one.

A redirect is not evidence of payment. The operator's service verifies the
signature and the expiry, takes the payment, and then confirms the credit on
`POST /payments/credit` above. That confirmation, and only that confirmation,
is what credits a balance. A tampered amount, a foreign account, an expired
link, or an unknown purpose fails verification and reaches no signature.

## Consent and automatic top-up

An account may ask EggPool to raise top-up requests on its behalf. That is a
charge the member did not initiate at the moment it happens, so it is gated on
recorded consent: `POST /account/billing/consent` stores one row per
`(account, terms version)` naming the on-behalf-of charges, the unscheduled
top-ups, and the cancellation route the member actually read. A top-up request
is enqueued only while the current terms version has consent on file, and an
operator who re-enables auto top-up after a failure needs that consent too.

A request is raised by a **threshold crossing**: when a settled request debits
the prepaid bucket and the remaining balance is at or below the account's
threshold, one row is written to `billing_topup_requests` keyed by the posting
that crossed it, so one crossing enqueues exactly once and a retry cannot
enqueue a second. The request is delivered to `topup_url` as a signed body over
the same single outbound transport owner the settlement delivery uses, with a
10 second timeout, 16-row due pages drained with at most 4 concurrent sends and
at most 8 pages within its bounded duty share. It reuses the settlement delivery
retry policy: capped backoff from 30 seconds to 24 hours, at most 10 attempts,
then `failed`. A terminal failure, or an
exhausted retry budget, **disables auto top-up for that account** rather than
asking again, and `/admin/billing` shows the pending and failed rows with a
re-enable action.

A delivered request is still not a credit. It is a message that says "this
account is below its threshold"; the credit arrives only if the operator's
service answers by confirming a payment on the credit route.

## Member and operator surfaces

The member surface is the billing panel on `/my-account`: both bucket balances
and the period end, the overflow toggle, a plan purchase and a top-up link,
the auto top-up setting, the consent state, and the last 20 postings. The
account identity always comes from the session, never from a form field, so a
member cannot address another account's ledger. The forms post to
`/account/billing/overflow`, `/account/billing/spend-order`,
`/account/billing/topup`, `/account/billing/plan`, `/account/billing/consent`,
and `/account/billing/auto-topup`; all six are mounted only when accounting is
enabled.

`/admin/billing` adds both balances per account, a reconciliation view, the
grant form, the adjustment form, the payment-boundary summary, and the pending
and failed top-up rows. The actions are `POST /admin/billing/grant`,
`POST /admin/billing/adjustment`, and `POST /admin/billing/topup/reenable`. A
single adjustment is bounded to 10,000 dollars and a single plan grant to
100,000 dollars, both audited. A negative adjustment that would take a bucket
below zero is refused instead of posting: a balance has a floor of zero, and a
clawback beyond the balance is a receivable the operator records by hand, not
a negative wallet.

## Reconciliation

Balances are derived, never authoritative. `billing_balance_cache` exists so
admission is one indexed read; its rows are maintained from postings inside
the same transaction, and the reconciliation view recomputes every balance
from the postings themselves. When the two disagree the view reports the
drift and repairs nothing: a silent repair would destroy the evidence of the
programming error that produced it. The cache carries a `>= 0` floor, so a
posting that would take a bucket negative aborts its transaction instead of
storing a number no operator could explain.

Three outbound facts are visible for reconciliation: the settlement record and
its delivery state (owning page in the settlement deep dive), the top-up
request rows with their attempts and last outcome, and the posting history per
account. EggPool can state what it asked for and what the operator confirmed.
It cannot read the operator's ledger, and it does not pretend to.

## Failure modes

| Condition | Behaviour |
|---|---|
| No `[payments]` section | No credit route, no checkout link, no top-up delivery. Accounting can still be enabled; grants and adjustments are the only credit doors. |
| Grant credential missing or empty | The route is not mounted. A request for it is a `404`, never an unauthenticated credit. |
| Signing key missing | No checkout link and no top-up body is built; the member form is refused rather than redirected unsigned. |
| Accounting disabled | No balance is read at admission, no `402` is reachable, no ledger row is written, and the member panel renders nothing. |
| A malformed optional URL | Config load fails closed with a diagnostic naming the leaf and never the value. |
| Operator unreachable | The request path is unaffected. Top-up requests stay pending and are retried on the lease; nothing blocks a member request. |

## Operator qualification procedure

This procedure records the external live evidence without turning the operator
service into a repository dependency. **The live run is external and has not
been performed by the repository tests or by this guide.** It remains the closure
condition of `public-deployment` M010; `public-production` M011 records the
repository-side route evidence and this reproducible procedure.

The operator needs the shipped release binary, a disposable public instance with
`[billing].allowance_accounting = true`, a configured `[payments]` section,
and a synthetic test account and plan. Supply the signing key and grant token
through their named environment variables, never on a command line, in a report,
or in a configuration file committed to source control. Record the shipped
agreement and EggPool version, the test window in UTC, and the command line with
secret values omitted.

### Procedure

1. **Checkout acceptance and expiry.** Open a member plan or top-up checkout,
   verify that a fresh signed link is accepted by the operator's service, and
   verify that a tampered amount, a foreign account, and an expired link are
   rejected. Record only the observed status or category and whether the browser
   left EggPool for the operator's page. Record that EggPool held no payment
   instrument, card datum, or processor credential.
2. **Authenticated credit confirmation.** Send one valid `POST /payments/credit`
   with the configured bearer credential and a synthetic payment reference.
   Record the response status and category, the before and after prepaid balance,
   and the posting, plan-period, and audit counts. Assert exactly one posting
   and one audit row and no plan period for a `topup`. Replay the exact same
   reference and amount and record the success status and unchanged counts and
   balance. Send the same reference with a different amount and record `409`
   with no posting, period, audit, or balance change.
3. **Consented top-up ask and confirmation.** With current recorded consent,
   set or cross the configured auto top-up threshold and observe one outbound
   top-up ask. Record the ask count, the pending request state, and that the ask
   credited nothing. Confirm a later authenticated payment for that ask and
   record that exactly one posting and one audit row resulted. Record the consent
   terms version and whether consent was current; never record the consent text
   or a credential.
4. **Reconciliation observations.** Read the operator-visible balance, posting
   history, pending or failed top-up rows, and the settlement/ledger surfaces
   available on this instance. Record the counts and sanitized state categories,
   then compare them with the operator's own ledger. Record any difference as a
   sanitized category; do not copy raw rows, raw errors, or customer data.
5. **Sanitization review.** Before publishing the record, remove or replace every
   credential, signing key, grant token, live URL or endpoint, and every
   customer-identifying value. Keep only the observed status or category,
   sanitized timestamps, bounded counts, and synthetic labels. If any secret,
   endpoint, prompt, request or response body, or customer datum remains, stop
   and do not publish the record.

### Evidence template

Use one row per scenario and keep the record bounded and sanitized.

| Field | Entry |
|---|---|
| Operator/service version (if disclosed) | `<safe version or omitted>` |
| Date and time (UTC) | `<ISO-8601 timestamp>` |
| Scenario | `checkout-accept`, `checkout-expire`, `credit-confirm`, `credit-replay`, `credit-conflict`, `topup-ask`, `topup-confirm`, or `reconcile` |
| Observed status or category | `<HTTP status or category-only label>` |
| Expected result | `<one sentence>` |
| Actual result | `<one sentence, category-only>` |
| Posting count | `<before> -> <after>` |
| Plan-period count | `<before> -> <after>` |
| Audit count | `<before> -> <after>` |
| Prepaid balance before/after (microdollars) | `<before> -> <after> or omitted>` |
| Consent state (when applicable) | `<current/absent/version label>` |
| Ask credited anything? | `yes/no/not applicable` |
| Sanitized note | `<bounded note with no secret, endpoint, or customer datum>` |

The record may state that a scenario was refused, replayed, or applied and may
give bounded counts. It must not contain a grant token, signing key, checkout or
top-up URL, email address, account username, IP address, prompt, request body,
response body, raw database error, or provider payload.

## What the operator owns

The checkout page, its processor relationship, the payment leg, the credit
confirmation, the top-up receiver, the tax and invoice duty, and every refund
and proration decision. EggPool owns the ledger it can prove from its own
postings and the audit trail of every grant, adjustment, and consent it
recorded.

## Reverting

Remove `[payments]`, set `allowance_accounting = false`, and restart: the
credit route unmounts, no balance is consulted, no `402` is reachable, and the
member and admin billing surfaces render nothing new. Existing postings, plan
periods, consent rows, and top-up requests remain readable in SQLite and are
never deleted or rewritten. No migration is reversed.
