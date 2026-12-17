# Request Admission and Wire Milestone 011 — Canonical usage cache accounting

Status: implemented

Corrective pass: `plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md` — an independent audit at baseline `b407ea6c` found four boundary cases of this milestone's correction: a valid cached Anthropic streaming response fails its usage frame as a malformed provider event, a provider that reports no cache counter yields no client-facing total, the console publishes a second cache-read share under a hit-rate label, and the operator re-pricing path prices a row written under the earlier convention as though it carried the current one. The two wire-kernel cases are corrected by that milestone; the console share belongs to the dashboard M015 and the operator boundary to the operations-cli M004. This plan's own work is implemented; the closure record's disposition is corrective pass required until the corrective milestones close.

Repository baseline: `5628614ad3530d7fb60e964ab8220c523a1da8a8`

Source roadmap:

- `plans/subsystems/request-admission-wire-roadmap.md#7-milestones`

Long-term requirements:

- `plans/000-long-term-specification.md` — §2 end-state invariants (one canonical request and response form; canonical intent is preserved and never re-derived per consumer), §3 ownership boundaries
- `plans/001-terminology-and-domain-model.md` — normative language for canonical usage, cache read, cache write, and settlement
- `plans/002-long-term-roadmap.md` — sustaining work must preserve public compatibility

Applicable ADRs:

- `plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md` (accepted
  2026-12-11). It decides the canonical convention, each consumer's
  derivation, the projection onto each target protocol, and the treatment of
  rows written before the change, and it qualifies the cache-read share
  formula of ADR-0024 and the input component of ADR-0014 as recorded there.

Primary class: invariant

## 1. Objective

One token-accounting convention, stated once and derived once, so quota,
settlement, the console's cache telemetry, and the published cache read share
agree with each other for every protocol.

## 2. Why this milestone is ready

The decision this milestone was blocked on is taken and accepted in
`plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md`. It names
the canonical convention, each consumer's derivation, the projection onto
each target protocol, and the treatment of rows written before the change.
No code dependency is missing and no other milestone must close first.

## 3. Current implementation evidence

**The canonical type states no convention.** `CanonicalUsage`
(`rust/crates/eggpool-wire/src/ir.rs:814`–`:824`) carries `input_tokens`,
`output_tokens`, `total_tokens`, `cached_input_tokens`,
`cache_read_input_tokens`, `cache_creation_input_tokens`,
`cache_write_input_tokens`, `reasoning_tokens`, and a
`CacheCounterStatus` (`:807`–`:811`). No field, doc comment, or accessor says
whether `input_tokens` already contains the cache read.

**Two codecs write opposite conventions.** The OpenAI-family decoder sets
`input_tokens` from `prompt_tokens`
(`rust/crates/eggpool-wire/src/codecs.rs:1462`) and the cache read from
`prompt_tokens_details.cached_tokens` (`:1469`); an OpenAI `prompt_tokens`
counts the cached tokens it served. The Anthropic decoder sets `input_tokens`
from `input_tokens` and the cache read from `cache_read_input_tokens`
(`:1501`–`:1516`); an Anthropic input count excludes the cache read. The same
field therefore means two different things depending on which provider
answered.

**Gemini cache reads are never parsed.** The Gemini decoder
(`rust/crates/eggpool-wire/src/additional_codecs.rs:1439`–`:1456`) reads only
`total_input_tokens`/`promptTokenCount`,
`total_output_tokens`/`candidatesTokenCount`, and `total_tokens`/
`totalTokenCount`, so `cache_counter_status` stays `NotReported`
(`:1421`–`:1424`). `cachedContentTokenCount` appears nowhere in the
repository. A Gemini response that served cache reads reports them as input
and no cache counter at all.

**The four consumers disagree.**

- Quota folds `input + output + cache_read + cache_write` into the rolling
  window (`rust/src/routing/router.rs:612`, sum at `:621`–`:624`), so an
  OpenAI cache read is counted twice and a Gemini cache read is counted once
  as ordinary input.
- Settlement builds `SettlementTokens` from the reported input and cache
  read (`rust/src/coordinator/finalization.rs:675`–`:678`) and prices each
  component separately (`rust/src/billing/settlement.rs:52`–`:56`), so an
  OpenAI cache read is billed at the input price *and* the cache read price,
  while a Gemini cache read is billed only at the input price and never at
  the cache read price.
- The public page publishes `cache_read / (input + cache_read)`
  (`rust/src/public_stats.rs:792`–`:795`), whose own doc comment
  (`:787`–`:791`) states that providers disagree about whether an input count
  already contains a read. Its call sites are
  `rust/src/db/repositories.rs:3134`, `:3176`, `:3219`, `:3252`, `:3399`,
  `:3523`, and `:3580`, and the projection repeats the same compromise at
  `:3141`–`:3146`.
- The console derives a third form: `cache_eligible_input_tokens` is
  `read + write + cached` and `cache_hit_ratio_known_only` is
  `read / (read + write)` (`rust/src/db/repositories.rs:1026`), while the
  tooltip beside it states a protocol-aware denominator
  (`rust/src/server/dashboard/render/runtime.rs:226`). The tooltip and the
  number it describes are not the same rule.

Nothing pins the convention. The codec tests assert each protocol's parsed
numbers; no test asserts a cross-protocol invariant a consumer could rely on.

## 4. Invariants that must not regress

- Canonical intent is preserved: a native provider response is never
  re-encoded, and a transcoded response carries the target protocol's own
  usage convention.
- One derivation exists. No consumer re-derives a cached or uncached count
  from raw counters; each reads the one derivation.
- An absent counter stays absent. `None` is not zero, and a price whose
  required counter is missing is not silently billed as if it were reported
  (`rust/src/billing/settlement.rs:24`).
- Settlement atomicity, the idempotency key, and the durable shortfall stay
  unchanged.
- Quota's saturating over-count on a corrupt value stays
  (`rust/src/routing/router.rs:614`–`:620`): a malformed huge usage
  over-counts quota rather than vanishing from the rolling window.
- The public figure keeps its no-caller-input property and its disclosure
  boundary; no query parameter selects a convention.
- No secret, prompt, raw body, or cache key enters diagnostics.

## 5. Scope

### In scope

- The convention every codec writes for `input_tokens` and the cache
  counters, including the Gemini `cachedContentTokenCount` counter.
- One derivation and its consumers: the quota window, settlement, the public
  cache read share, and the console's cache telemetry.
- The transcoded-response projection of the convention onto each target
  protocol.
- Regression tests and one guard per consumer.

### Explicitly out of scope

- The tariff, its prices, the free-model path, and the billing arithmetic.
- Budget admission, rate tiers, and allowance accounting.
- Public page layout, windows, periods, and the read budget.
- Backfilling or rewriting stored rows, unless the record requires it.
- Adding a protocol or a codec.

## 6. Required production changes

- `rust/crates/eggpool-wire/src/ir.rs`: state the convention on the type and
  make it checkable, so a consumer cannot read the field under the wrong
  assumption.
- `rust/crates/eggpool-wire/src/codecs.rs` and
  `rust/crates/eggpool-wire/src/additional_codecs.rs`: write the canonical
  convention from each provider's own counters, including Gemini's
  `cachedContentTokenCount` and its cache counter status.
- One derivation used by `rust/src/routing/router.rs` (quota),
  `rust/src/coordinator/finalization.rs` (settlement),
  `rust/src/public_stats.rs` (published share), and
  `rust/src/db/repositories.rs` (console telemetry).
- Protocol projection on transcode encode, so the target client reads its own
  protocol's convention.
- If the record requires a stored marker for rows written before the change,
  that marker, its additive migration, and its read path are in scope;
  without the record they are not.

## 7. Ordered work packages

### Work package A — Record the convention (blocking)

Intent:

The decision is taken once, in a durable record, before any consumer changes.

Required changes:

Raise the ADR that states the canonical convention, the derivation each
consumer uses, the projection onto each protocol, and the treatment of rows
written before the change. It must also decide whether the published figure
is recomputed over a mixed history or stated with its boundary.

Acceptance evidence:

- An accepted record exists and this plan cites it, replacing the `Applicable
  ADRs` section above.
- This plan's status moves from `blocked` to `ready` in the same change that
  records the acceptance.

### Work package B — One convention in the wire kernel

Intent:

One meaning per field, written by every codec that produces it.

Required changes:

Normalise the OpenAI-family and Anthropic decoders to the recorded
convention, parse the Gemini cache read and cache write counters, and set
`cache_counter_status` from what the provider actually reported. Keep the
native response bytes untouched.

Acceptance evidence:

- A table-driven codec test with a cached prompt for each protocol asserting
  the canonical fields and the status.
- A test asserting a Gemini response carrying `cachedContentTokenCount`
  reports `Reported` and a response without it reports `NotReported`, and
  that neither is read as zero.

### Work package C — One derivation, four consumers

Intent:

The same traffic produces one quota charge, one billed amount, one published
share, and one console figure.

Required changes:

Replace the four derivations with the recorded one. Quota keeps its saturating
fold; settlement keeps its required-counter gate; the public share and the
console telemetry read the same derivation so the tooltip describes the
number beside it.

Acceptance evidence:

- A test feeding one usage record per protocol through the derivation and
  asserting the four consumers agree.
- A settlement test asserting a cache read is priced once, at its own price,
  for each protocol.
- A public-share test asserting a fully cached OpenAI prompt and a fully
  cached Anthropic prompt of equal size publish the same share.

### Work package D — Projection on transcode encode

Intent:

A transcoded response tells the target client what its protocol means.

Required changes:

Project the canonical convention onto the target protocol's counters on
encode, and leave a native passthrough byte-identical.

Acceptance evidence:

- A transcode test in each direction asserting the encoded counters and an
  unchanged native body.

## 8. Failure, cancellation, restart, contention semantics

- A missing counter stays missing through every consumer; no path substitutes
  zero for `None`.
- Settlement keeps its transaction boundary, its idempotency key, and its
  refusal when a required counter is unreported.
- A restart changes nothing: the convention is a property of the code, and a
  stored row keeps whatever it was written with.
- Concurrent requests share no mutable convention state; the derivation is
  pure.

## 9. Compatibility and migration

Native responses are byte-identical. Transcoded responses change only where
the previous value was wrong for the target protocol. Charged amounts and
published figures change for cached traffic, which is the purpose of the
correction and must be stated in the record. Rows written before the change
keep the convention they were written with; whether the change stores a
marker or states a boundary is work package A's decision. No backfill without
it.

## 10. Required tests

- Wire kernel: per-protocol codec tests with cached prompts, including
  Gemini.
- Derivation: one table across the protocols, asserting the four consumers
  agree.
- Settlement: one priced cache read per protocol; an unreported required
  counter still refuses.
- Public statistics: equal cached prompts across protocols publish an equal
  share; a zero-input request still publishes zero.
- `rust/tests/wire_codecs.rs`, `rust/tests/wire_stream.rs`,
  `rust/tests/quota.rs`, `rust/tests/billing.rs` (or the target that owns
  settlement), and the public-statistics tests.

Serial: `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test wire_codecs -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test wire_stream -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test quota -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
```

## 12. Documentation updates

- The public statistics methodology block and its operator documentation, so
  the published figure's definition matches the derivation.
- The console cache tooltip (`rust/src/server/dashboard/render/runtime.rs:226`),
  which must describe the number it sits beside.
- `AGENTS.md`'s cache-share sentence, if the recorded convention changes the
  ratio's definition.
- The wire kernel's canonical usage documentation.

## 13. Acceptance criteria

- One definition of every usage counter exists, and no consumer re-derives
  one.
- The same cached traffic produces one quota charge, one billed amount, one
  published share, and one console figure, whichever protocol answered.
- A Gemini response reporting `cachedContentTokenCount` publishes a cache
  read share and is priced at the cache read price.
- An unreported counter stays absent and is never billed as zero.
- Native response bytes are unchanged.

## 14. Stop conditions

Stop and report rather than improvise when:

- the record is not accepted;
- the correction would change the wire-visible usage of a native response;
- a stored marker or a migration is needed and the record does not decide it;
- the change would alter a price, a tariff revision, or budget admission;
- the derivation cannot be shared without moving settlement arithmetic or
  quota scoring out of their owning modules.

## 15. Closure evidence required

- A citation of the accepted record.
- The per-protocol codec results and the four-consumer agreement test, with
  the pre-correction disagreement shown as the failing observation.
- The settlement and public-share tests, each shown failing on a deliberate
  revert.
- A statement of the figure and amount movement a real cached run would see,
  or an explicit statement that no live billed run was performed.
- The gate results, with the commands actually run.

## 16. Handoff notes

- Do not start at work package B. The decision is the milestone.
- Keep the change inside the wire kernel and the four named consumers; a
  fifth consumer found during implementation is a stop condition, not a
  silent addition.
- Stored rows are not repairable in place; do not attempt a backfill.
- Rust tests are serial.
