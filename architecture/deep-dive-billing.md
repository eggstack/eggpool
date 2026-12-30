# Deep Dive: Billing Settlement

Status: describes the `public-paid` settlement boundary accepted in
[ADR-0014](../plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md),
the prepaid ledger and plan allowance accepted in
[ADR-0015](../plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md),
and member-directed spend order and funding-source rate tiers in
[ADR-0016](../plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md).
It also covers the operator payment boundary that credits the ledger.

## Ownership boundary

`rust/src/billing/` owns billing domain behavior: tariff and settlement
math/policy (`tariff.rs`, `settlement.rs`), the delivery state machine,
scheduler, and contract-1 body (`delivery.rs`, `contract.rs`), prepaid-ledger
and spend-order policy (`ledger.rs`, `funding_source.rs`), and the operator
payment boundary (`payments.rs`). Typed persistence lives in
`rust/src/db/domains/billing_{ledger,tariff,payments,delivery}.rs`; billing
modules retain validation, calculations, policy, and transport-facing shapes,
not SQL or driver access. See the [database deep dive](deep-dive-database.md)
for operation and transaction details.

The module does not own an HTTP client. Delivery is built per generation on the
same `providers::transport::ProviderHttpClient` every provider uses, so there is
exactly one outbound transport owner and no second client crate. The module also
does not own the request lifecycle: settlement sequencing remains in
`coordinator/finalization.rs`, while persistence runs in
`db/domains/coordinator_finalization.rs` inside the existing
`TransactionKind::Finalization` transaction. Billing never opens a second
connection or transaction, and no network call is held across finalization.

The settlement half runs only under `public-paid`: on the other profiles no
admission snapshot read, no settlement row, no delivery task, no admin page, and
no CLI surface beyond a "not configured" line.

The ledger half is profile-independent and has its own switch,
`[billing].allowance_accounting`. Accounting is not a deployment profile because
a private instance can owe a member a prepaid balance without ever producing a
settlement record (ADR-0015 decision 5): with accounting on under `local`, the
ledger posts and zero settlements are written. The tariff snapshot gate widens
to `billing_enabled || accounting_enabled` so a debit is priced from a captured
revision, while the settlement insert additionally requires
`settlement_enabled`.

## The settlement record

One completed logical request produces at most one row in
`billing_settlements`, and the row is immutable. It carries:

| Column | Meaning |
|---|---|
| `settlement_id` | 16 CSPRNG bytes as 32 lowercase hex characters. Generated at write time, stable for the life of the record, and used as the idempotency key. |
| `request_id` | The logical request's `proxy_request_id`. `UNIQUE`, which is the durable "at most one record per request" rule. |
| `user_id` | The opaque user id. No username, address, prompt, or response content ever appears. |
| `plan_id`, `plan_assignment_version` | The plan the request ran under, both `NULL` otherwise. |
| `tariff_revision` | The revision captured when the request was **admitted**, not when it completed. |
| five token columns | `input`, `output`, `cache_read`, `cache_write`, `reasoning`. |
| four price columns | The microdollars-per-million components actually applied, so the amount stays auditable after a later tariff edit. |
| `amount_microdollars` | Integer USD microdollars. |
| `currency` | `'USD'`, the only value contract 1 accepts. |
| `free` | `1` exactly when the applied tariff is an explicit free marker. |
| `created_at` | UTC. |

There is no foreign key to `users`, `commercial_plans`, or `requests`. A
settlement outlives the rows it names, and a cascade would rewrite history. No
production path issues `UPDATE` or `DELETE` against this table; a tooling guard
asserts that absence rather than trusting review.

**The amount** is the sum over the four priced components of
`tokens * price / 1_000_000` with integer division *per component*, in `i128`
intermediates. Rounding is per component, never across components, and no
floating-point value participates anywhere. If the sum cannot be represented as
a non-negative `i64`, the write is an invariant failure logged without any
amount and no record is written.

**Billable** requires all of: the profile is `public-paid`; the request is a
completed logical request (not a selector's internal attempt, not a failed
attempt); `requests.tariff_revision` is set; a tariff row still exists at that
revision for the request's `(provider_id, model_id)`; and **every component with
a non-zero applied price has a reported count**. That last rule is the one that
matters: no priced component is ever priced from a defaulted zero, so a provider
that reports input but not output produces no record at all rather than one that
undercharges the output side. A component whose applied price is zero needs no
report, and reasoning tokens have no price in contract 1.

`free = 1` with amount 0 is a distinct outcome from no record: "explicitly free"
is a fact, "unbillable" is a gap the operator sees reported.

## The admission snapshot

Inside the publication transaction, and only when the generation's profile is
`public-paid`, two reads run before the request row is inserted: one join of
`billing_tariff_state` with the current revision's row for the request's
`(provider_id, model_id)`, and, when the request is attributed to a user, the
user's `plan_id` and `version`. Their values become
`requests.tariff_revision`, `requests.plan_id`, and
`requests.plan_assignment_version` on the existing `INSERT INTO requests`.

Two properties follow. A tariff edit during the request cannot change what it
settles at, because the revision was captured at admission. And a tariff lookup
failure fails the publication — it never degrades to a zero price, because a
zero would be indistinguishable from a free path.

Under the other profiles the flag is false, both reads are skipped, and the
three columns stay `NULL`: the request path pays nothing for a feature it is
not using, and no statement is added to its transaction.

## The finalization insert and the outbox

Inside the existing finalization closure, after the request row's terminal
transition and only when *this* attempt performed it, and before the budget
folds, the settlement is written conditionally. The insert is
`INSERT ... ON CONFLICT(request_id) DO NOTHING`, so a repeated finalization is
a no-op; the delivery row is inserted only when the insert reported a change.
The settlement row is its own outbox: a crash after commit loses no charge, and
a re-run cannot reset delivery state.

Ordering matters. The terminal transition decides whether this attempt owns the
outcome, so the settlement follows it; the budget folds consume the same usage
facts, so the settlement precedes them and sees the values exactly as recorded.

## Delivery

`billing_settlement_delivery` holds one row per settlement with `state`
(`pending`, `delivered`, `failed`), `attempts`, `cycle_started_at`,
`next_attempt_at`, `last_outcome`, `reference`, `delivered_at`, and
`manual_retries`, indexed on `(state, next_attempt_at, settlement_id)`.

The request is a plain HTTPS POST with `Authorization: Bearer <secret>`,
`Content-Type: application/json`, `Idempotency-Key: <settlement_id>`, and
`EggPool-Contract: 1`. The body is serialized from the stored row, so a retry
is byte-identical and an idempotent receiver cannot double-charge. Response
bodies are read with a 16 KiB bound and never logged.

Classification is a total function over status, outcome category, and the
presence of a reference — never over a message string:

| Outcome | State |
|---|---|
| `2xx` with a non-empty `reference` of at most 128 characters | `delivered`, reference stored |
| `2xx` without a reference | `failed` with `last_outcome = missing_reference_<status>` (contract violation: without the reference the operator cannot reconcile) |
| `409` | `delivered`, storing a reference when the body carries one |
| `408`, `425`, `429`, any `5xx`, a timeout, a transport failure | stays `pending`, retried as `http_retryable` |
| any other `4xx` | `failed` with `last_outcome = http_status_<status>` |
| anything else (`1xx`, `3xx`) | `failed` with `last_outcome = http_unexpected_<status>` |

The terminal outcome always carries the numeric status, so an operator can tell a
rejected credential from a rejected payload by reading the row instead of a log
line.

Backoff is `min(30 s * 2^(attempts-1), 24 h)`, with a hard ceiling of 10
attempts or 7 days in the cycle, whichever comes first, after which the record
is `failed`. Those four numbers are constants, not configuration: an operator
cannot widen them into an unbounded retry.

`billing_delivery` is the eighth `RUNTIME_TASK_NAMES` entry and runs on a 15 s
fixed delay as `ActiveGenerationLeased`, like every other leased task. One
fenced callback owns four named sequential duties with bounded shares: plan
period expiry (5 s), settlement delivery (25 s), top-up delivery (20 s), and
billing diagnostic summary refresh (10 s) within a 60 s code-owned allocation.
Settlement delivery selects due rows from
the index in `(next_attempt_at, settlement_id)` order up to
`[billing].batch_size` per page, sends at most `DELIVERY_MAX_IN_FLIGHT` (8)
requests concurrently, and drains at most `DELIVERY_MAX_BATCHES_PER_PASS` (8)
pages under a 60 s pass deadline. Each page is recorded through the row-locked
compare-and-set repository operation before the next page is read, a pass-local
set rejects duplicate identifiers across snapshots, and no SQL transaction spans
a network send. At the deadline no new send starts, in-flight sends are aborted,
and only results that completed before the cutoff are recorded within the
bounded drain grace; an aborted or ambiguous row stays pending/due under its
unchanged idempotency key. Cancellation or leader-lease loss aborts the owned
send tasks promptly without marking a row delivered. A pass runs outside every
request, publication, and finalization transaction. With no `[billing]` section
or no leased generation it does nothing and scans nothing.

The fourth duty keeps the operator billing diagnostic read model current without
any request-path scan. Each tick runs `billing::summary::refresh_bounded` for
its 10 s share: it starts a pass, resumes an active pass, or abandons a pass
whose liveness timestamp is older than 300 s of database time; advances at most
one 256-row keyset page of each incomplete scan (delivery state counts, the
fixed seven-day unbillable count anchored to the pass start, and
cache-vs-postings reconciliation); and publishes the singleton snapshot only
when all three scans of the same pass finish. Cursors, partial aggregates, and
at most 16 findings are written atomically with the page cursor under the
pass-id fence, so a stale pass cannot advance or publish and a failed or
cancelled tick leaves the last complete snapshot intact. A completed snapshot is
fresh for 300 s of database time. The read model is derived, disposable, and
non-authoritative: it never repairs a reconciliation difference, never writes a
ledger, balance, settlement, request, or plan row, and has no configuration
leaf. Missing tables or a failed summary read are treated as unavailable, never
zero.

An unreachable endpoint therefore never delays or fails a request: the durable
local row is the boundary of record, and the network is a courier.

## The prepaid ledger

A balance is never a mutable column. `billing_ledger_postings` is append-only
and holds every fact: an account, a bucket (`plan_allowance` or `prepaid`), a
kind (`grant`, `topup`, `usage`, `expiry`, `refund`, `chargeback`,
`adjustment`), an integer microdollar amount that is never zero, a source
(`source_kind`, `source_id`), and the plan and period it belongs to when it
belongs to one. The ledger replay key includes `account_id` with source kind,
source id, bucket, and posting kind: a source posts at most once per account,
bucket, and kind. A replayed settlement or repeated credit confirmation writes
nothing, while one request may still debit both buckets because those rows
differ in bucket.

`billing_balance_cache` exists for admission, not for authority. It holds one
row per `(account, bucket)` and is maintained from postings by an `AFTER INSERT`
trigger inside the same transaction. The trigger is `UPDATE` then `INSERT`, not
an upsert, and that is deliberate: SQLite evaluates a proposed row's `CHECK`
before it takes an upsert's `DO UPDATE` branch, so a debit-valued upsert row
would trip the non-negative floor on every debit. The two statements add to an
existing bucket and create the row only for the credit that opens it, which
keeps the floor exact in both directions - a negative balance aborts, and so
does a debit against an absent bucket.

The floor is structural. A `CHECK (balance_microdollars >= 0)` on the cache
means no programming error can store a negative balance: a clawback larger than
the balance is a receivable the operator records by hand (ADR-0015 decision 6).
The reconciliation read recomputes every balance from the postings themselves
and reports the difference; it never repairs one, because a silent repair would
destroy the evidence of the error that produced it.

Integer microdollars only. No floating-point value participates in a balance, a
debit, a grant, or an amount comparison, and no amount is derived from a plan's
display price.

## The admission split and the refusal

`billing_account_settings` stores the member's spend preference and its optional
expiry. `admission_split` reads them and compares expiry lazily inside the
admission transaction. A missing or `auto` preference and an
expired `prepaid_first` preference resolve to plan-first; `plan_only` also uses
plan-first but excludes prepaid; `prepaid_first` allocates prepaid first and
uses plan allowance as its fallback. `active_holds` subtracts the account's
non-expired in-flight splits from both buckets, so two concurrent admissions
cannot spend the same microdollar and a crashed request cannot hold funds past
its TTL. It reads one bound through the shared database UTC helper and uses it
for the expiry predicate. The user- and instance-budget active-hold sums and
concurrency counts use that helper too; expired reservations contribute zero
to request, token, cost, and concurrency totals.

Inside the publication transaction and before the request row is inserted, the
split is fixed and written to `billing_reservation_splits`. Its `spend_order` is
the order snapshot, alongside the plan and prepaid portions, period, overflow
decision, and reservation-hold expiry. It is never recomputed, so a later
preference change or expiry cannot reorder an in-flight request. The member
preference has one persistence writer, `persist_spend_preference`: the new spend
order handler and the legacy overflow handler both use it, with the latter
mapping only to `auto` or `plan_only` rather than creating a second write path.

An unfunded split returns `PublicationError::InsufficientFunds` and the write
step commits no request row, which is the whole point of refusing before the
insert: the caller gets `402` with the code `insufficient_balance` and a
`topup_hint_microdollars` figure, no provider attempt is consumed, and no
request exists to fail later. The refusal is answered at the endpoint and does
not travel through the provider-failure classifier or the account backoff, so a
member out of money cannot mark a provider unhealthy or push an account into
cooldown.

An admission hold moves no money. Only settlement does. Startup crash
reconciliation is the exception for dead work: when it interrupts a pending
request it also moves that request's active reservation split to `released`
with `released_at` set and posts nothing, and an already-interrupted request's
leftover active split is released on a later bounded pass. Cached balances,
ledger postings, and settled splits are untouched; normal finalization
settlement and release behavior is unchanged.

## The free row and the unpriced refusal

The tariff snapshot read inside the publication transaction keeps the `free`
marker beside the revision, because the marker is a fact about the price and
not about the member. A complete row whose four components are all zero is an
explicit free price: the operator has said that this provider/model pair
costs nothing. Under allowance accounting the split hold for such a request
is `0` instead of the budget hold, so a member with no plan allowance and no
prepaid balance is admitted rather than refused with `402`. The split row is
still written, with zero amounts, so release and settlement stay uniform and
auditable.

Free does not bypass operator cost accounting. The budget permit and the
budget hold above the split are unchanged, so a free request still counts
toward the per-user and the instance budget, because the operator still pays
the upstream.

A missing price is a different thing. When accounting is enabled and the
snapshot is incomplete — no complete tariff row for the request's
`(provider_id, model_id)` — the admission returns
`PublicationError::ModelNotPriced` and the endpoint answers `409` with the
stable code `model_not_priced`. That refusal is distinct from
`InsufficientFunds`: a member cannot fix it, it carries no top-up hint, it
does not enter account backoff, and it is not classified as a provider
failure. It rolls the transaction back exactly as an unfunded split does, so
no request row, no attempt row, and no routing decision row is written and the
claim is released. With accounting off the tariff snapshot is not read, so the
same request is unaffected.

An absent price is never read as free. The operator surface keeps the three
states apart: a stored complete zero row is free, a model with no complete row
is unpriced, and a priced row is priced.

## The settlement debit and the shortfall

Inside the existing finalization closure, after the terminal transition that
this attempt owns and before the budget folds, `settle_usage` captures one
shared database UTC bound and selects exactly one split for the request that is
still active, including its stored `spend_order`. The admission TTL only
removes an expired split from active holds; a late settlement or recovery
still debits usage against the active split. The function applies that
admission-time order when debiting the buckets; it does not re-read the member
preference. Split selection, ledger postings, and the guarded
`active`-to-`settled` update share one transaction. The update must affect
exactly one row; if its guard conflicts, the transaction rolls back every
posting. A missing/unknown, released, or settled split returns no usage outcome
and creates no ledger posting. Plan-first consumes plan allowance
before any permitted prepaid draw; prepaid-first consumes prepaid before
falling back to plan allowance. Each bucket posts at most one `usage` row,
sourced by the settlement id when a settlement exists and otherwise by the
request id.

A cost above an active split does not become a negative bucket and does not
move the debit to a later request. The excess is written to
`billing_reservation_splits.shortfall_microdollars`, which is the only durable
record of it; each bucket ends at zero, preserving the prepaid non-negative
floor. The ledger does not rebuild `user_budget_reservations`; it consumes the
split the admission wrote.

## Financial write-path lock discipline

Every financial write transaction owns one account's row lock for its whole
transaction. `lock_account_guard` in `db/domains/billing_ledger.rs` selects
the `users` row with the backend's row-lock clause once, records whether the
account exists, and returns a transaction-scoped `LockedAccount` guard that is
neither `Send` nor valid across connections. The guard caches the settings row
lock and each bucket balance row lock it has already taken, and invalidates a
cached bucket when it inserts a posting and the settings cache after a settings
write. One transaction therefore locks the account row once, the settings row
at most once, each bucket balance row at most once, and then the period, split,
and posting rows in their existing order.

`admission_split`/`write_split`, `settle_usage_guarded`,
`apply_adjustment`, `open_plan_period`, `release_split`, and every payment
command (`apply_credit_grant`, `record_consent`, `set_auto_topup`,
`maybe_enqueue_topup_guarded`, `record_topup_result`,
`reenable_auto_topup`) acquire one guard in the top-level transaction and pass
it through guarded helpers; a helper never calls the unguarded account-lock
path. The standalone lock-acquiring wrappers are test-only or narrow
compatibility entries, and a source guard pins that production helpers use only
guarded operations inside `sql_transaction_by_name`. Finalization acquires one
account guard before `settle_usage_guarded` and reuses it for
`maybe_enqueue_topup_guarded`, so settlement and threshold-crossing enqueue
share one account lock and commit atomically; publication acquires its guard in
`begin_admission_split` and reuses it in `write_split` across the request
insert. Guard cache invalidation preserves missing-row defaults and
reconciliation reads; the append-only postings, trigger-maintained balance
cache, non-negative CHECK, replay keys, shortfall recording, and all existing
isolation and transaction boundaries are unchanged. No lock is held across
network I/O.

Multi-account expiry resolves the bounded due set first and acquires guards for
the distinct accounts in sorted account-id order inside one transaction, so due
order cannot invert the lock order and two concurrent expiry passes cannot
deadlock; each account is locked once and each due period is still conditioned
on `state = 'open'` and `period_end <= datetime('now')`. A pass with no due
period performs a checked no-op read with the declared row-lock witness and
writes nothing.

## Plan periods, grants, and expiry

`billing_plan_periods` carries the frozen grant, the plan and its price, the
multiplier when an administrator expressed the grant that way, the period
bounds, a state (`open`, `closed`, `expired`), a rollover cap, and the operator's
payment reference when a rail opened it. A partial unique index allows at most
one `open` period per account, because the spend order has exactly one allowance
to draw from.

`commercial_plans.grant_microdollars` is the absolute dollar quota and
`grant_multiplier_bps` is only a way to express it, so opening a period resolves
one integer grant and freezes it into the period row and its grant posting. A
grant above the plan's stored value or a multiplier with no price is refused
before any row is written, and one plan period grant is bounded to 100,000
dollars. Period bounds are canonical UTC `YYYY-MM-DD HH:MM:SS` calendar
timestamps, so SQL text comparison against `datetime('now')` always matches the
real timeline.

A rail-reference replay is answered from the frozen grant posting before the
current plan row is read, so editing the plan after the sale never turns a
confirmed payment into a conflict. A rail-opened period freezes the amount the
rail charged as its period price, so the payment boundary compares the rail
amount with the frozen period price and replay identity stays exact even when
the plan price changed before the first confirmation.

A plan-allowance adjustment posted while an open unexpired period exists is
tagged with that period and counts in expiry accounting; an adjustment outside
a period remains untagged bucket credit.

The plan-period rail-reference replay key is scoped by account, and the
ledger source key is account-scoped as well. Within one account, a repeated
reference for the same purpose and amount is a replay; a different amount is a
conflict that posts nothing. The same reference on a different account is
independent, and a plan grant and top-up are separate purposes in one account.

The leased `billing_delivery` loop also expires due periods: for each open
period whose end has passed it posts `-min(remaining allowance, bucket balance)`
as an `expiry` posting and marks the period `expired`. The transaction locks
each distinct due account once in sorted order (see "Financial write-path lock
discipline" above), so concurrent passes converge without deadlock and the
zero-due pass is an idempotent checked no-op. The remaining allowance
accounts for usage and in-period plan adjustments tagged with the period, so a
positive in-period adjustment is forfeited with the period grant instead of
surviving as unspendable balance. Expiry therefore cannot go negative and never
touches prepaid, and rollover is zero by default - the cap column exists for a
later milestone, not as a silent carry-over.

## The operator payment boundary

EggPool holds no payment instrument, no cardholder datum, and no processor
credential, and no processor SDK is linked. Money becomes balance through
exactly one inbound fact: an authenticated credit confirmation on
`POST /payments/credit`. A browser redirect, a callback, or a client claim is
never evidence of payment, so nothing credits from one.

The route is the only one in the tree whose caller is an external service
rather than a browser session, an agent credential, or the shared inference key.
It is mounted only when `[payments]` carries a grant credential, the handler
compares that credential in constant time itself, the body limit is 4 KiB, and
the payload denies unknown fields. A refusal records one
`payment_grant_rejected` security event with the `operator_service` principal,
which gives the caller its own principal class instead of reusing a user or an
agent. The authentication exemption that lets it through is state-aware: it is
guarded by `grants_mounted()` inside `authenticate` and the path is never added
to the profile-blind `is_unconditionally_public` list, so an instance without
the credential answers `404` and never admits an anonymous write.

The confirmation is idempotent on the operator's own payment reference. A
`topup` credits the prepaid bucket with the confirmed amount; a `plan` opens a
period and credits the plan's **frozen quota**, not the amount the rail charged,
because the quota is what the plan promises. The period bounds come from the
confirmation, never from a local calendar assumption.

The signed checkout link is a redirect, not a payment record. The canonical form
is `v1|account|purpose|plan|amount|issued|expires`, signed with HMAC-SHA256 and
valid for at most 15 minutes, and `verify_checkout` is the reference rule the
operator's service implements. A tampered amount, a foreign account, an expired
link, or an unknown purpose fails verification and reaches no signature. Money
still arrives only through the credit route.

Automatic top-up is a member preference gated on recorded consent.
`billing_payment_consent` stores one row per `(account, terms version)` naming
the on-behalf-of charges, the unscheduled top-ups, and the cancellation route the
member actually saw; raising a request, and re-enabling auto top-up after a
failure, both require consent for the current version. One threshold crossing on
a prepaid debit writes one `billing_topup_requests` row keyed by the posting that
crossed it (`UNIQUE(account_id, posting_id)`), so a retry cannot enqueue a second
ask. Delivery reuses the single leased `billing_delivery` loop, its one outbound
transport owner, and its fixed retry policy with a 10 second timeout, 16 rows per
page, up to `TOPUP_MAX_IN_FLIGHT` (4) concurrent sends, at most
`TOPUP_MAX_BATCHES_PER_PASS` (8) pages under its bounded duty share, and a
pass-local duplicate guard; each result is recorded once through the unchanged
compare-and-set repository operation. A terminal failure or an exhausted retry
budget disables the preference once in the same transaction rather than asking
again. A delivery is not a credit.

## Member surface

The member money surface is the billing panel on `/my-account`, not `/account`
(the password page): both balances and the period end, the overflow toggle, a
plan purchase and a top-up link, the auto top-up setting, the consent state, and
the last 20 postings. Its forms post to `/account/billing/*`, every one is
session-authenticated with a CSRF token, and the account identity always comes
from the session and never from a form field, so a member cannot address another
account's ledger or raise a request against it. The panel and all six member
money writes require a member session: an administrator keeps `/admin/billing`,
sees no member billing panel on `/my-account`, and receives `403`
(`Member access required.`) from every `/account/billing/*` write after CSRF
validation. The panel renders nothing when accounting is off, so an instance
that does not use the ledger carries no empty billing surface.

## Secret and content rules

The bearer credential is a configuration secret (`SecretString`) resolved from
`[billing].token` or `[billing].token_env`, held only in memory, and exposed
only where the header is built. It is never written to SQLite, never exported,
never rendered by `Debug`, and never printed by `check-config` or `status`:
those lines report host and scheme only, and the endpoint path is treated as
sensitive too.

A settlement row and its export carry opaque ids, token counts, prices, and an
amount. They carry no prompt, no response, no provider credential, and no
address, so an export can leave the instance without leaking content.

## Operator surfaces

`GET /admin/billing` shows the tariff with its revision, the recent settlements
(bounded to 200) with state, attempts, and last outcome, and the bounded
diagnostic summary: pending, delivered, failed, and unbillable counts plus the
bounded reconciliation findings. The page issues a constant number of bounded
reads and never scans delivery, request, ledger, or balance history. The
summary is rendered with explicit state: unavailable, not yet computed,
in-progress (with completed scans of 3), stale (with the last completion
timestamp), or fresh; an unknown count is never shown as zero, and a truncated
finding list says how many mismatched buckets are hidden beyond the 16 stored.
The unbillable scan covers a fixed seven-day window anchored to the pass start
and reads the request rows' own snapshot columns. Only a completed logical
request that captured a tariff revision can be unbillable, so under `local` or
`public-invited` the count is zero instead of every request the instance ever
served.

`GET /api/status` keeps the `billing` object keys `configured`, `pending`, and
`failed`. `pending` and `failed` are JSON `null` unless a completed snapshot is
fresh (within 300 s of database time) and no refresh pass is active; the status
handler reads only the bounded summary and never runs a full-history aggregate.

`POST /admin/billing/tariff` prices one `(provider_id, model_id)` path: it
writes one full revision at `revision + 1` with a compare-and-swap on the
previous revision, so a concurrent edit loses cleanly instead of producing a
partial set, and it writes one `billing_tariff_update` audit row naming the
revision. Both ids are trimmed before validation: the admission snapshot looks a
path up by exact id, so a stray space would price a row no request can match.

`POST /admin/billing/settlements/{settlement_id}/retry` reopens a `failed` record as
`pending` with a fresh cycle, keeps the original `settlement_id` and body, and
writes one `billing_settlement_retry` audit row. Two retries produce two audit
rows and still one record. The answer distinguishes the cases: a redirect for a
reopened record, `404` when no settlement carries that id, and `409` when the
record exists but is not `failed` - that click is still audited, because it is an
operator action, but it never implies a redelivery.

`eggpool settlements export --since --until --out <path|->` streams JSONL, one
line per settlement with the contract body plus a `delivery` object, bounded by
a clamped `--limit` (default 500, maximum 2000). Stdout is never mixed with
diagnostics.

`POST /admin/billing/grant` opens one plan period for an account, bounded to
100,000 dollars of frozen quota and audited as `billing_plan_grant`; the same
plan with an open period already in force is a `409`, not a second allowance.
`POST /admin/billing/adjustment` posts one audited credit or debit against a
named bucket, bounded to 10,000 dollars per posting, and answers `409` with the
floor refusal instead of storing a negative balance. The page itself adds both
balances per account, the reconciliation view with its drift report, a
payment-boundary summary that names hosts and never a URL or a credential, and
the pending and failed top-up rows with a re-enable action.

## Durable tables

| Migration | Tables |
|---|---|
| 74 `billing_settlement` | `billing_tariff_state`, `billing_tariff_revisions`, `billing_settlements`, `billing_settlement_delivery`, and `requests.tariff_revision`, `requests.plan_id`, `requests.plan_assignment_version` |
| 75 `prepaid_ledger` | `billing_ledger_postings`, `billing_balance_cache`, `billing_account_settings`, `billing_plan_periods`, `billing_reservation_splits`, and `commercial_plans.grant_microdollars`, `commercial_plans.grant_multiplier_bps` |
| 76 `payment_boundary` | `billing_payment_consent`, `billing_topup_requests`, auto-top-up columns on `billing_account_settings`, and `billing_plan_periods.rail_reference` |
| 91 `billing_diagnostic` | `billing_diagnostic_refresh`, `billing_diagnostic_progress`, `billing_diagnostic_findings`, and `billing_diagnostic_snapshot` (derived, non-authoritative, no triggers) |

Immutability is structural rather than conventional: the billable facts and the
delivery state live in different tables with different owners, the billable
table has no `UPDATE` or `DELETE` path in production code, and
`billing_tariff_revisions` only ever grows. A revision is a complete snapshot —
an edit copies the current rows forward and appends at `revision + 1` — so
pricing a request is one indexed lookup with no interval arithmetic.

## Invariants

- A charge always traces to one immutable settlement record carrying a tariff
  revision, the applied prices, and an integer microdollar amount. Nothing bills
  from `cost_microdollars`, a budget usage row, a dashboard total, or a plan
  price.
- No priced component is priced from a defaulted zero: a missing count for a
  component whose applied price is non-zero makes the whole request unbillable.
- A repeated finalization writes no second record; a retried delivery reuses the
  id, the key, and a byte-identical body.
- No request waits on the endpoint, and no request fails because of it.
- The bearer credential appears in no row, export, log, diagnostic, or status
  line.
- `local` and `public-invited` write no settlement row, add no settlement query
  to their request path, and build no delivery client.
- A balance is the sum of immutable postings. The cache is a read model for
  admission; drift is reported by reconciliation and never repaired in place.
- An admission hold moves no money, and a refusal writes no request row, adds no
  posting, and consumes no provider attempt.
- A debit never takes a bucket below zero. A cost above the admission split is a
  durable shortfall, never a negative balance and never a charge to the next
  request.
- Money enters a bucket only through a grant, a top-up, or an operator
  adjustment, and a grant or top-up only after an authenticated operator
  confirmation. A redirect is never evidence of payment.
- A top-up request is an outbound ask, not a credit: one threshold crossing
  enqueues one request, and a delivery writes no posting.
- No payment instrument, cardholder datum, processor credential, or processor SDK
  exists anywhere in the tree.
- The billing diagnostic summary is derived and disposable: it never decides a
  balance, settlement, admission, or authorization outcome, never repairs a
  reconciliation difference, and an unavailable, incomplete, or stale summary is
  reported as unknown or null rather than zero.
