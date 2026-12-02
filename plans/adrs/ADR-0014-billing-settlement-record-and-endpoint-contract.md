# ADR-0014: Billing settlement record and endpoint contract

Status: accepted

Date: 2026-12-01

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 14: a charge derives only from an immutable settlement record)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md` (M007)

## Context

ADR-0013 decision 4 makes EggPool software and the operator the service: no
hosted service, no merchant-of-record duty, and no payment instrument in
EggPool storage. Decision 5 makes a charge a fact that must trace to an
immutable settlement record, never to an advisory estimate.

M003 added durable commercial plans and their limits. M004 added the
per-account redistribution attestation. Neither produces a charge. The
roadmap's M007 is the boundary where metered usage becomes a record an operator
can bill from, and it has no agreed contract: which fields a settlement record
carries, how it reaches the operator's accounting system, how a retry avoids a
double charge, how a delivery is reconciled, and what happens when that system
is unreachable are all unspecified today.

Three implementation facts constrain the answer.

First, the money already exists in two incompatible qualities.
`ProviderBudgetConfig.max_microdollars_per_million_tokens` is the only price
source a hard USD budget accepts and it is snapshotted per generation;
`user_budget_usage` and `instance_budget_usage` mix provider-reported,
locally estimated, and reservation-fallback cost and carry
`unknown_token_requests` and `unknown_cost_requests`. Billing from those
aggregates would bill an estimate, which decision 5 forbids.

Second, the runtime has no outbound billing client. Provider transport is
exact-pinned `eggfetch` with high-level URL, retry, redirect, and Basic-auth
deliberately excluded; `operations/update.rs` is a separate bounded
Hyper/Rustls client for release metadata. A third owner, or a new dependency,
is a decision this ADR should not leave to an implementation plan.

Third, request completion is already a single SQLite transaction. A delivery
that runs inside it would put a network round trip on the request path and a
remote failure inside the publication boundary, which the architecture forbids.

The operator direction of 2026-12-01 settles the shape: metered charging from
an operator-set per-token upstream cost, explicit free model paths, and
delivery pushed to an operator-configured endpoint rather than a named
provider.

## Decision drivers

- Keep the billable fact honest: a charge is computed from the tariff the
  request was admitted under, never from telemetry, estimates, or a plan price.
- Name no provider. Any accounting system that can receive an HTTPS POST can
  be the boundary.
- Never let the boundary fail a request. Delivery is asynchronous, retried, and
  observable.
- Never double-charge on retry, even across a crash between send and
  acknowledgement.
- Keep payment instruments and cardholder data out of EggPool entirely.
- Stay bounded: fixed record size, bounded batches, capped backoff, bounded
  state, no unbounded scan.

## Considered options

### Option A — Ledger plus immutable export only

The settlement ledger is authoritative and the operator exports it. Benefits:
no network client, no retry state, smallest surface. Costs: the operator must
pull and reconcile by hand, and "pushed" delivery was explicitly requested.
Rejected by direction.

### Option B — Provider-specific integration (a hosted billing vendor's SDK or webhook schema)

Benefits: the vendor supplies idempotency and reconciliation tooling. Costs:
locks the runtime to one vendor, pulls a vendor SDK and its credentials into a
product whose specification forbids merchant-of-record duties, and makes a
second vendor a rewrite. Rejected.

### Option C — Operator-configured HTTPS endpoint with a fixed JSON contract, delivered from a durable outbox

Benefits: provider-agnostic; the contract is small enough to audit; the
settlement row is the outbox, so a crash cannot lose a charge; at-least-once
delivery with a stable idempotency key is sufficient for an idempotent
receiver. Costs: the operator must implement or host an idempotent receiver,
and EggPool cannot query it to prove what it stored.

Selected.

## Decision

### 1. The settlement record is the unit of charge

One completed request under the `public-paid` profile produces at most one
settlement record, written when the request's usage is finalized. The record
is immutable once written and is never amended. Contract 1 defines no
correction, adjustment, refund, or credit record, and the body carries no
field for one: an adjustment is an entry in the operator's own ledger, made
from the exported facts, not a second EggPool record (see Consequences).

The record carries:

- `settlement_id`: 32 hex characters, generated at write time, stable for the
  life of the record and used as the idempotency key;
- `request_id`: the logical request identifier already used by attribution,
  so a retried request settles once;
- `user_id`: the opaque user id. No username, email address, prompt, or
  response content appears in a settlement record;
- `plan_id` and `plan_assignment_version` when the request ran under a
  plan, both `null` otherwise;
- `tariff_revision`: the revision of the operator-set per-token cost that was
  captured when the request was admitted;
- `tokens`: `input`, `output`, `cache_read`, `cache_write`, and
  `reasoning` counts, so a cache-heavy request is priced from the same
  breakdown the tariff uses;
- `prices_microdollars_per_million`: the four price components actually
  applied, so the amount is auditable after a later tariff edit;
- `amount_microdollars`: integer microdollars, computed as the sum over
  components of `tokens * price / 1_000_000` with integer division per
  component. No floating point is used anywhere in the amount;
- `currency`: `USD`. Microdollars are the storage unit; no other currency
  is supported in contract 1;
- `free`: `true` exactly when the applied tariff is an explicit free
  marker; then `amount_microdollars` is 0;
- `created_at`: RFC 3339 UTC.

A request is **not** billable, and produces no settlement record, when any of
these holds: no tariff is configured for its model path, its token counts are
unknown, or it ran under `local` or `public-invited`. Those requests
increment existing unknown-usage counters and are reported to the operator;
they never produce a zero-amount record. Zero means "explicitly free", not
"not priced".

The plan price in a commercial plan is metadata. It is never the amount owed,
and a settlement record does not carry it as a charge.

### 2. Delivery is a push to an operator-configured endpoint

Exactly one HTTPS endpoint is configured by the operator, with a bearer
credential held in configuration as a secret. Contract version 1 is a single
record per request:

```http
POST <configured endpoint>
Authorization: Bearer <configured secret>
Content-Type: application/json
Idempotency-Key: <settlement_id>
EggPool-Contract: 1
```

```json
{
  "contract": 1,
  "settlement_id": "b7c1e0f2a94d4c0f8d3e5a6b7c8d9e0f",
  "request_id": "req_01jg8m4s9c",
  "user_id": "8f14e45fceea167a",
  "plan_id": "team-monthly",
  "plan_assignment_version": 4,
  "tariff_revision": 12,
  "tokens": {
    "input": 1520,
    "output": 480,
    "cache_read": 900,
    "cache_write": 0,
    "reasoning": 0
  },
  "prices_microdollars_per_million": {
    "input": 3000000,
    "output": 12000000,
    "cache_read": 300000,
    "cache_write": 3750000
  },
  "amount_microdollars": 11142,
  "currency": "USD",
  "free": false,
  "created_at": "2026-12-01T18:00:00Z"
}
```

A successful delivery is a 2xx response whose JSON body carries a non-empty
`reference` of at most 128 characters, which is stored on the record. A 2xx
without a reference is a contract violation and is treated as a terminal
failure, not a success: without the reference the operator cannot reconcile.

TLS is required. A plain `http` endpoint is accepted only for a loopback
host, for local qualification. The bearer credential is a configuration
secret; the endpoint URL is treated as sensitive in diagnostics, with userinfo
and query redacted.

No payment instrument, card field, or cardholder datum is part of this
contract, and none may be added. If an operator's system needs instruments,
that exchange happens outside EggPool and outside this boundary.

### 3. Idempotency is the settlement id

`settlement_id` is the idempotency key in the header and in the body. The
receiver must treat two requests carrying the same key as one record and may
answer with the same `reference`.

A retry re-sends the identical body under the same key. This is why the record
is immutable: a retry that carried a different amount under the same key would
be a correctness defect at the receiver.

The sender never invents a second key to force a redelivery, and a manual
operator retry reuses the original key rather than minting a new one. There is
no correction record in contract 1; a disputed amount is the operator's to
adjust with their own credit instrument, and the record stays as sent.

### 4. Reconciliation is one-way, and says so

Delivery is at-least-once with a stable key. The receiver acknowledges with its
reference; EggPool stores that reference and the delivery attempt facts. There
is no query API in contract 1, so EggPool cannot prove what the receiver
stored, and this ADR does not pretend otherwise.

Reconciliation therefore consists of:

- a durable delivery state per record: `pending`, `delivered`, or
  `failed`, with attempt count, last transport or HTTP outcome, next attempt
  time, stored reference, and delivery timestamp;
- a periodic bounded pass that selects due `pending` records in creation
  order, up to a fixed batch, and attempts delivery outside the request path;
- an operator-visible summary of pending and failed counts, and a JSONL export
  of settlement records and their delivery facts that is the authoritative
  statement of what EggPool charged;
- a manual retry action for a failed record, audited, which resets the attempt
  schedule and keeps the original key.

Two-way reconciliation is explicitly out of scope: it would require a
receiver-side query contract that no generic endpoint can be assumed to offer.

### 5. Unreachable behaviour is bounded and never reaches a request

- A network failure, a timeout, a 408, a 425, a 429, or any 5xx is retryable.
  The record stays `pending` and is retried with capped exponential backoff,
  from 30 seconds up to 24 hours, for at most 10 attempts or 7 days, whichever
  comes first.
- A 409 is treated as an accepted duplicate: the record is marked delivered;
  a reference is stored when the body carries one.
- Any other 4xx is terminal: the record becomes `failed` with the status
  recorded, because repeating a request the receiver rejected as malformed or
  unauthorized only hides a misconfiguration.
- A 2xx whose body lacks a reference is terminal, as above.
- Exhausting the attempt budget makes the record `failed`. It is never
  deleted, never silently dropped, and never replaced by an estimate.

No request waits on the endpoint, and no request fails because the endpoint is
unreachable. The local ledger has the opposite duty: the settlement row must be
durable before any delivery is attempted, so the write rides the existing
durable finalization transaction rather than a second commit. That path retries
within a bounded budget and reports exhaustion as a finalization error rather
than a silent success; where a pending finalization is dropped outside a
runtime context it logs, releases the claim, and leaves the durable attempt for
reconciliation. The same owners carry a settlement write failure. The boundary
of record is the local SQLite row, the network is a courier, and a delivery
never moves that boundary.

### 6. Ownership boundaries

- EggPool owns the record, its immutability, the tariff snapshot, the attempt
  state, and the export.
- The operator owns the endpoint, its credentials, its storage, and its
  idempotent receiver.
- EggPool computes no tax, issues no invoice, performs no refund or proration,
  and stores no instrument. Those remain the operator's duties under ADR-0013
  decision 4.

## Consequences

### Positive

- No provider lock-in: any HTTPS receiver implementing one small contract can
  be the boundary.
- A charge is auditable end to end: amount, applied prices, tariff revision,
  token breakdown, and the receiver's reference are all on the record.
- A crash between send and acknowledgement cannot double-charge, because the
  key is the record.
- The request path keeps its current shape: no network on it, and the
  settlement row is part of the existing durable finalization write rather than
  a second commit.

### Negative

- The operator must implement an idempotent receiver and store the reference;
  a receiver that ignores the key will double-charge.
- Reconciliation is one-way. EggPool can state what it sent and what the
  receiver acknowledged, not what the receiver stored.
- Terminal 4xx failures need operator attention; the retry schedule will not
  rescue a misconfigured endpoint.
- Contract 1 fixes USD microdollars; a second currency needs a new contract
  version.

### Neutral or deferred

- Batching multiple records per request is deferred; single-record delivery
  keeps partial success impossible.
- Request signing beyond a bearer credential is deferred; TLS plus a bearer
  token is the contract-1 authentication model.
- Tax, refunds, proration, credit notes, and dunning are out of scope.

## Compatibility and migration

Contract 1 is versioned in the header and in the body. A receiver must ignore
unknown fields, so a later additive field is not a breaking change. A breaking
change, a second currency, or a new authentication mechanism requires contract
version 2 and a new decision record; contract 1 stays served until the
operator migrates.

Storage is additive: a settlement table and its delivery columns arrive through
an append-only migration, the schema head advances, and existing databases gain
empty tables. No existing table changes shape, and no request path changes for
`local` or `public-invited`.

The tariff itself is an operator-editable store read at admission, not a
second configuration price. A request settles at the revision it was admitted
under even if the tariff changes before finalization.

## Security and reliability implications

- The bearer credential is a configuration secret, never stored in SQLite,
  never exported, never logged.
- Settlement records carry opaque ids and token counts only. They carry no
  prompt, response, credential, or provider secret, so an export can leave the
  instance without leaking content.
- A compromised endpoint receives metered facts, not credentials or content.
- Delivery state is bounded: fixed batch size, capped attempts, a bounded
  backoff, and no unbounded scan.
- A terminal failure is visible rather than retried forever, and a manual retry
  is audited.
- The local settlement write rides the durable finalization path, so a full
  disk or a database failure surfaces through its retry and reconciliation
  instead of becoming an estimate or a silent omission.

## Verification

An implementation conforms when:

- every charge traces to a settlement record with a tariff revision, an applied
  price snapshot, and an integer microdollar amount;
- a request with no tariff, unknown tokens, or a non-paid profile produces no
  settlement record and is reported as unbillable;
- an explicit free path produces a record with `free: true` and amount 0,
  distinguishable from an unbillable request;
- a retried delivery of the same settlement id produces one receiver record and
  one stored reference;
- a 5xx or a network failure leaves the record pending and retryable; a 400 or
  a 401 makes it failed and visible; a 409 is accepted as a duplicate;
- the endpoint's absence never delays or fails a request;
- `local` and `public-invited` produce no settlement rows;
- the bearer secret appears in no log, diagnostic, or export.

## Supersession

None. This ADR refines ADR-0013 decisions 4 and 5 into a contract; it
supersedes no earlier record.
