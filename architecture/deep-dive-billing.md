# Deep Dive: Billing Settlement

Status: describes the `public-paid` settlement boundary as accepted in
[ADR-0014](../plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md).

## Ownership boundary

`rust/src/billing/` owns four things and nothing else: the operator tariff and
its revisions (`tariff.rs`), the settlement record and its amount arithmetic
(`settlement.rs`), the delivery state machine and its scheduler
(`delivery.rs`), and the contract-1 wire body (`contract.rs`). SQL lives beside
the other repository SQL in `rust/src/db/`, so the module's business logic
carries no statement text.

The module does not own an HTTP client. Delivery is built per generation on the
same `providers::transport::ProviderHttpClient` every provider uses, so there is
exactly one outbound transport owner and no second client crate. The module also
does not own the request lifecycle: the settlement insert rides
`coordinator/finalization.rs`'s existing `TransactionKind::Finalization`
transaction, and it never opens a second connection, a second transaction, or a
network call.

Nothing here runs under `local` or `public-invited`. The profile is the switch:
no admission snapshot read, no settlement row, no delivery task, no admin page,
and no CLI surface beyond a "not configured" line.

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
fixed delay as `ActiveGenerationLeased`, like every other leased task. A pass
selects due rows from the index in `(next_attempt_at, settlement_id)` order up
to `[billing].batch_size`, delivers them one at a time with the configured
timeout, stops at a 60 s deadline, and leaves the remainder for the next tick. A
pass runs outside every request, publication, and finalization transaction. With
no `[billing]` section or no leased generation it does nothing and scans
nothing.

An unreachable endpoint therefore never delays or fails a request: the durable
local row is the boundary of record, and the network is a courier.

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
(bounded to 200) with state, attempts, and last outcome, and the pending,
delivered, failed, and unbillable counts. The unbillable count is computed from
the request rows' own snapshot columns over a fixed window - it needs no new
table and no estimate. Only a completed logical request that captured a tariff
revision can be unbillable, so under `local` or `public-invited` the count is
zero instead of every request the instance ever served.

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

## Durable tables

| Migration | Tables |
|---|---|
| 74 `billing_settlement` | `billing_tariff_state`, `billing_tariff_revisions`, `billing_settlements`, `billing_settlement_delivery`, and `requests.tariff_revision`, `requests.plan_id`, `requests.plan_assignment_version` |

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
- `local` and `public-invited` write no row, add no query to their request path,
  and build no client.
