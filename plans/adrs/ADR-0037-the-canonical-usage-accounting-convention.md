# ADR-0037: The canonical usage accounting convention

Status: accepted

Date: 2026-12-11

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/request-admission-wire-roadmap.md`
- `plans/subsystems/routing-selection-roadmap.md`
- `plans/subsystems/public-deployment-roadmap.md`
- `plans/subsystems/dashboard-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (**the cache-read share formula stays; the disagreement it names ends** —
  every other decision of that record stays in force)
- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`
  (**the priced components stay; how the input component is counted changes** —
  the record's transaction, idempotency, and reconciliation rules stay in
  force)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (**the disclosure boundary stays; the figure it discloses has one
  definition**)

## Context

The canonical usage type carries an input count, an output count, cache
counters, and a cache counter status, but it states no convention. Two
decoders write opposite conventions: the OpenAI-family decoder takes the
input count from a prompt count that already contains the cached tokens it
served, while the Anthropic decoder takes it from an input count that
excludes the cache read. The Gemini decoder reads no cache counter at all, so
a Gemini response that served cached tokens reports them as ordinary input
and reports no cache counter.

Four consumers then derive their own quantities from those numbers, and they
disagree. Quota folds the input count, the output count, the cache read, and
the cache write into one rolling window, so an OpenAI cache read is counted
twice and a Gemini cache read is counted once as ordinary input. Settlement
builds its priced components from the same fields, so an OpenAI cache read is
billed at the input price and again at the cache read price, while a Gemini
cache read is billed only at the input price and never at the cache read
price. The public statistics page publishes a cache-read share whose own
documentation says that providers disagree about whether an input count
already contains a read. The console publishes a third form, whose tooltip
beside it describes a rule the number next to it does not follow.

Nothing pins the convention, so the choice belongs to a durable record
rather than to a codec. It is a data-semantics and public-figure decision:
it changes charged amounts for cached traffic and the published share. The
milestone that implements it is
`plans/implementation/request-admission-wire/011-canonical-usage-cache-accounting.md`.

## Decision drivers

- One meaning per counter, so quota, settlement, the console, and the public
  page cannot disagree about the same traffic.
- A cached token is counted once in the quota window and priced once.
- A provider that reports no cache counter stays absent, never zero.
- The published figure keeps its no-caller-input property and its disclosure
  boundary.
- Stored rows are not rewritten in place.

## Considered options

### Option A — The input count excludes the cache read

The canonical input count is the uncached input; the cache read is its own
counter; the prompt size is their sum.

Benefits: the cache read is a separate, addable quantity, so a consumer adds
it once and prices it once; Anthropic's native shape is the baseline, so the
OpenAI-family and Gemini decoders subtract their cached subset; the provider
total token count stays correct as reported.

Costs: the OpenAI-family and Gemini decoders must subtract, which changes
the stored input count for cached traffic and therefore the charged amount
and the published share for that traffic; rows written before the change
carry the old meaning.

Failure modes: a subtraction that clamps at zero would silently lose a
cached subset, so the decoders must not clamp silently; a provider that
reports a cached count larger than its prompt count would produce a negative
input count, which must fail closed rather than wrap.

### Option B — The input count includes the cache read

The canonical input count is the provider's prompt count; the cache read is
a subset of it and must never be added again.

Benefits: no decoder arithmetic changes for the OpenAI-family and Gemini
shapes, and the stored input count keeps its present meaning.

Costs: every consumer must know whether the input count already contains
the read before it adds the cache read, which is exactly the knowledge the
canonical type is supposed to carry; the Anthropic decoder must add its
cache read to reach the same shape, so the two families still differ in
meaning at the type level; a consumer that forgets produces a silent
double count.

Failure modes: the double count reappears at the first consumer that treats
the fields independently, and it is invisible in the totals.

### Option C — Each provider keeps its own convention

No normalisation; each consumer keeps its own arithmetic and a per-protocol
correction.

Benefits: no codec changes and no movement in stored or published figures.

Costs: four consumers keep four derivations, the public figure keeps
publishing a compromise, and the milestone's stated objective is not met.

Failure modes: none new; the existing defect persists.

## Decision

Option A is selected.

**1. The canonical convention.** In the canonical usage type,
`input_tokens` is the uncached input and excludes the cache read.
`cache_read_input_tokens` is the number of tokens the provider served from
cache. `cache_creation_input_tokens` and `cache_write_input_tokens` are
the tokens the provider wrote to cache. `cached_input_tokens` is the total
cached input, the cache read plus the cache write. The prompt size is
`input_tokens + cache_read_input_tokens`, and `total_tokens` is the
canonical total, the prompt size plus the output count. The type states this
convention on the type, so a consumer cannot read a field under the wrong
assumption. It also carries the provider's reported prompt count beside the
canonical one, so a stored row keeps both the normalized count and the count
the provider reported, and the two are comparable across the change.

**2. The decoders write the convention.** The OpenAI-family decoder reads
the cached subset from the prompt details and subtracts it from the prompt
count, so the input count is uncached. The Anthropic decoder keeps its
native shape, because its input count already excludes the cache read. The
Gemini decoder reads the cached content counter, subtracts it from the
prompt count, reports the cache counter status from what the provider
actually reported, and no longer reports a Gemini cache read as ordinary
input. A subtraction never clamps silently: a provider that reports a cached
count larger than its prompt count is a malformed usage report and fails the
attempt closed. The native response bytes are unchanged.

**3. One derivation, and the consumers that read it.** The derivation
lives with the canonical type and is read, not re-derived, by every consumer.

- The quota rolling window folds the uncached input, the output, the cache
  read, and the cache write, each exactly once, keeping its existing
  saturating behaviour on a malformed value.
- Settlement prices the uncached input at the input price, the cache read at
  the cache read price, and the cache write at the cache write price. A
  cache read is priced once, at its own price, whichever provider answered.
  The existing required-counter gate is unchanged: a price whose required
  counter was not reported is not billed as if it were zero.
- The published cache-read share is the cache read over the prompt size, the
  uncached input plus the cache read. It is never called a hit rate, and it
  has no caller-controlled input.
- The console cache telemetry reads the same derivation, and the tooltip
  beside each number describes the rule that number follows.
- The user budget and the instance budget fold the prompt size and the output
  count, so a cached prompt is charged against its budget once, exactly as it
  was before this change, whichever provider answered.
- The legacy operator pricing projection stops deciding for itself whether an
  input count already contains a read, and the console and public aggregate
  token totals read the same derivation instead of adding a cache counter to
  an input count that may already contain it.

A consumer that is not one of these is not a fifth derivation: it is either a
reader of the derivation or the subject of a new record.

**4. The protocol projection.** A transcoded response carries the target
protocol's own counters: an OpenAI-shaped target reports a prompt count that
contains the cached tokens it served, and an Anthropic-shaped target reports
an input count that excludes the cache read. A native response is forwarded
byte-identically and is never re-encoded.

**5. Rows written before the change.** No row is rewritten and no per-row
marker is added. The stored counters of an earlier row keep the meaning they
were written with. A row written after the change carries both the
uncached input and the provider's reported prompt count; a row written
before it carries the provider's count in both. Every figure computed from
stored rows states its boundary: the cache-read share over a window that contains pre-change rows
is understated for that portion, because those rows' input count already
contained the cache read. The public methodology and the console telemetry
say so in one sentence each. A future record may add a marker or a boundary
rule; this record does not, and no backfill is performed.

**6. An absent counter stays absent.** A provider that reports no cache
counter yields the not-reported status and no counter value. A consumer never
substitutes zero for an unreported counter, and a missing counter is never
billed as a reported zero.

## Consequences

### Positive

- One cache read is counted once in the quota window and priced once.
- The same cached traffic produces one quota charge, one billed amount, one
  published share, and one console figure, whichever protocol answered.
- A Gemini response that reports a cached content count publishes a cache
  read and is priced at the cache read price.
- The console tooltip and the number beside it describe one rule.
- The published figure keeps its no-caller-input property and its disclosure
  boundary.

### Negative

- Charged amounts change for cached traffic, which is the purpose of the
  correction: a cache read that was billed at the input price and again at
  the cache read price is now billed once, at the cache read price.
- The published cache-read share changes for cached traffic.
- The stored input count changes meaning for OpenAI-family and Gemini
  traffic written after the change.
- The stored input count for Anthropic-family traffic does not change, so
  rows of different families in the same window do not share one historical
  meaning; the stated boundary covers this.

### Neutral or deferred

- The tariff, its prices, the free-model path, budget admission, rate tiers,
  and the billing arithmetic are unchanged.
- The public page layout, its windows, its periods, and its read budget are
  unchanged.
- No protocol, codec, or subscription is added.
- No row is rewritten; a future record may decide a marker or a boundary
  rule for the pre-change rows.

## Compatibility and migration

Native responses are byte-identical. A transcoded response changes only
where the previous value was wrong for the target protocol. No schema
migration, no configuration leaf, and no stored marker are added. Stored
rows written before the change keep their counters and are covered by the
stated boundary. The public statistics methodology block, its operator
documentation, the console cache tooltip, the wire kernel's canonical usage
documentation, and the repository's own cache-share sentence are updated to
match this record.

## Security and reliability implications

No secret, prompt, raw body, or cache key is affected: the convention moves
token counts between existing columns. The derivation is pure and holds no
shared mutable state, so concurrent requests cannot observe a different
convention from one another. Settlement keeps its transaction boundary, its
idempotency key, and its refusal when a required counter is unreported. A
restart changes nothing: the convention is a property of the code, and a
stored row keeps whatever it was written with.

## Verification

- A table-driven codec test per protocol, with a cached prompt, asserting the
  canonical fields and the cache counter status.
- A Gemini response carrying a cached content count reports the reported
  status, and one without it reports the not-reported status; neither is
  read as zero.
- One derivation test per protocol, asserting that the quota window, the
  settlement amount, the published share, and the console figure agree for
  the same usage.
- A settlement test per protocol asserting a cache read is priced once, at
  its own price.
- A published-share test asserting that an equally sized fully cached
  OpenAI prompt and fully cached Anthropic prompt publish the same share.
- A transcoding test per direction asserting the encoded counters follow the
  target protocol's convention and that a native body is unchanged.

## Supersession

None. This record qualifies the cache-read share formula of ADR-0024 and the
input component of ADR-0014 as stated above; it does not rewrite either
record and does not change any other decision of them.
