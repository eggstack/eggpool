# Request Admission and Wire Milestone 012 — Canonical usage boundary cases: Anthropic stream validation and total-token availability

Status: implemented

Repository baseline: `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`

Source roadmap:

- `plans/subsystems/request-admission-wire-roadmap.md#7-milestones`

Long-term requirements:

- `plans/000-long-term-specification.md` — §2 end-state invariants (one canonical request and response form; canonical intent is preserved and never re-derived per consumer), §3 ownership boundaries
- `plans/001-terminology-and-domain-model.md` — normative language for canonical usage, cache read, cache write, and settlement
- `plans/002-long-term-roadmap.md` — sustaining work must preserve public compatibility

Applicable ADRs:

- `plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md` (accepted
  2026-12-11). It already decides the behavior this milestone corrects:
  decision 2 states that the Anthropic decoder keeps its native shape because
  its input count already excludes the cache read, and decision 1 defines the
  prompt size as the uncached input plus the cache read. This milestone
  corrects the code to that decision; it does not reopen, supersede, or
  amend the record.

Primary class: invariant

## 1. Objective

Two bounded outcomes, both inside the wire kernel's canonical usage contract:

1. A valid Anthropic streaming usage frame never fails the stream, and the
   streaming path applies the same Anthropic rule as the finite path.
2. The canonical total-token rule is stated once and applied identically by
   the finite decoder, the streaming decoder, and the outbound projection, so
   a provider that reports no cache counter does not silently lose the total
   on the client-facing payload.

## 2. Why this milestone is ready

No hard dependency is open. ADR-0037 is accepted and decides both points. The
original milestone M011 is implemented; this is a corrective pass over two of
its boundary cases, registered as
`plans/implementation/request-admission-wire/011-canonical-usage-cache-accounting.md`
and the closure record `plans/closure/request-admission-wire/011-status.md`,
whose disposition moved to `corrective pass required` after the audit at
baseline `b407ea6c`. No other subsystem must close first: the console
surfaces that carry a second share are corrected by the dashboard milestone,
and the operator re-pricing boundary by the operations-cli milestone.

## 3. Current implementation evidence

**A valid Anthropic stream fails at the usage frame.** The SSE decoder
validates every frame that carries a usage object
(`rust/crates/eggpool-wire/src/stream.rs:1313` calls
`validate_usage_prompt` at `:1214`). The validator reads the reported
prompt count and the cache read for the frame's protocol and requires the
first to contain the second
(`rust/crates/eggpool-wire/src/stream.rs:1246`–`:1249`, calling
`CanonicalUsage::uncached_input_tokens` at
`rust/crates/eggpool-wire/src/ir.rs:853`, whose subtraction is
`checked_sub`). For Anthropic the validator reads `input_tokens` as the
reported prompt count and `cache_read_input_tokens` as the cache read
(`rust/crates/eggpool-wire/src/stream.rs:1236`–`:1244`). An Anthropic
input count excludes the cache read — the finite decoder relies on exactly
that and performs no subtraction
(`rust/crates/eggpool-wire/src/codecs.rs:1508`–`:1523`) — so a cached
prefix of 99,000 tokens beside 1,000 fresh tokens makes the validator
subtract a larger number from a smaller one, and the frame fails as
`CodecError::new(CodecReasonCode::MalformedProviderEvent)`. The whole
stream fails with it, before any client byte is produced.

**The finite and streaming decoders disagree.** The finite Anthropic arm
(`rust/crates/eggpool-wire/src/codecs.rs:1508`–`:1523`) keeps the native
input count and never calls `uncached_input_tokens`; the streaming
validator does. The same provider traffic is therefore accepted by the
finite path and rejected by the streaming path.

**A provider that reports no cache counter loses the total.** The canonical
derivation computes the prompt size as the uncached input zipped with the
cache read, and the total as the prompt size plus the output
(`rust/crates/eggpool-wire/src/ir.rs:888`–`:897`), so an absent
cache-read counter makes both absent. The outbound OpenAI-shaped projection
emits `total_tokens` only when the canonical total or the provider's own
total is present
(`rust/crates/eggpool-wire/src/codecs.rs:1541`,
`rust/crates/eggpool-wire/src/additional_codecs.rs:1345`,
`rust/crates/eggpool-wire/src/stream.rs:1812`). An Anthropic upstream that
reports no cache counter has no provider total, so the client-facing usage
object omits `total_tokens`, where the pre-correction code published the
input plus the output. The persisted `total_tokens_reported` column carries
the same absence
(`rust/src/coordinator/finite.rs:2440`,
`rust/src/coordinator/streaming/terminal.rs:753`).

**The observation fixture records the change but not its pre-correction
value.** The `missing_fields` case in
`tests/fixtures/wire/compatibility-observations.json` moved from
`total_tokens: 2` to `total_tokens: null`, and the fixture's
`usage_pre_correction` block keeps the pre-correction values for the three
reported-cache cases only.

**The Anthropic cache-write path is no longer exercised.** The Anthropic
fixture input at `rust/tests/wire_qualification.rs:1196`–`:1198` no
longer carries `cache_creation_input_tokens`, so the Anthropic
creation-to-write projection and its cached total are asserted nowhere in
the qualification fixture.

**Why the original verification did not find these.** The milestone's
acceptance evidence was a deliberate-revert demonstration on the single
derivation point plus a per-protocol table of the consumers, and every
fixture it used was driven from stored usage objects. The streaming Anthropic
fixture carries an input count of 7 beside a cache read of 3
(`rust/tests/wire_stream.rs:467`), a shape the containment check accepts;
only a response whose cache read exceeds its reported input count contradicts
it, and no fixture in the tree has that shape. The finite Anthropic decoder
had no counterpart validation, so the two paths were never compared against
each other. The total-token rule was asserted through the canonical counters
rather than through the client-facing payload of a provider that reports no
cache counter, so that case had no fixture: the observation fixture's
pre-correction block holds the three reported-cache cases only.

## 4. Invariants that must not regress

- A native response is forwarded byte-identically and is never re-encoded.
- A malformed OpenAI-family or Gemini usage report — a cache read larger
  than the reported prompt count — still fails the attempt closed. Only the
  Anthropic containment rule changes, because Anthropic's input count
  excludes the cache read by construction.
- An absent counter stays absent: no consumer substitutes zero for an
  unreported cache counter, and a missing counter is never billed as a
  reported zero.
- One derivation: the prompt size, the total, the quota fold, and the
  cache-read share are derived once in `eggpool-wire` and read by every
  consumer.
- The wire kernel stays sans-I/O: no runtime, transport, storage, or
  configuration dependency enters `rust/crates/eggpool-wire/`.
- No new dependency, configuration leaf, schema migration, or public status
  code is added by this milestone.

## 5. Scope

### In scope

- The Anthropic branch of the streaming usage validation.
- The canonical total-token availability rule and its use by the finite
  decoder, the streaming decoder, and the outbound projection.
- The observation fixture's pre-correction record for every case whose value
  changed.
- The Anthropic cache-write fixture case.

### Explicitly out of scope

- The console surfaces that publish a second cache-read share: corrected by
  the dashboard corrective milestone.
- The operator cost re-pricing boundary for rows written before the
  convention: corrected by the operations-cli corrective milestone.
- The milestone-identifier and closure-claim governance defects: corrected by
  the planning-governance corrective milestone.
- Any change to the quota fold, the settlement arithmetic, the published
  share formula, the tariff, or a price.

## 6. Required production changes

- `rust/crates/eggpool-wire/src/stream.rs`: the Anthropic arm of the
  streaming usage validation must apply the Anthropic rule — the reported
  input count already excludes the cache read — instead of the
  containment check the OpenAI-family and Gemini arms apply. The containment
  check for those two protocols stays exactly as it is.
- `rust/crates/eggpool-wire/src/ir.rs`: the canonical derivation must state
  and apply one total-token rule for every protocol, and the rule must be
  readable without a second derivation. The absent-counter rule of ADR-0037
  decision 6 continues to govern the counter itself.
- `rust/crates/eggpool-wire/src/codecs.rs` and
  `rust/crates/eggpool-wire/src/additional_codecs.rs`: the finite decoder,
  the streaming decoder, and the outbound projection must read that one
  rule, so the finite and streaming paths produce the same total for the
  same provider usage.
- `rust/src/coordinator/finite.rs` and
  `rust/src/coordinator/streaming/terminal.rs`: the persisted
  `total_tokens_reported` value follows the same rule on both paths.

## 7. Ordered work packages

### Work package A — The Anthropic streaming usage frame never fails

Intent: a valid Anthropic usage frame is accepted, and an invalid one still
fails closed.

Required changes:

- Give the streaming usage validation the per-protocol rule it needs: the
  OpenAI-family and Gemini arms keep the containment check, the Anthropic
  arm keeps its native input count and validates only that the counters it
  does compare are well formed.
- Keep the check before the event is handed to the caller, so a malformed
  frame still ends the stream rather than corrupting it.

Acceptance evidence:

- A streaming Anthropic frame whose cache read exceeds its input count
  decodes successfully and the stream completes.
- A streaming OpenAI-family frame whose cache read exceeds its reported
  prompt count still fails as a malformed provider event.
- The finite Anthropic decoder and the streaming Anthropic decoder produce
  the same canonical usage for the same provider usage object.

### Work package B — One total-token rule for every protocol

Intent: the client-facing total is derived once and behaves identically on
the finite and streaming paths.

Required changes:

- State the total-token rule on the canonical type next to the derivation
  it belongs to, including what an unreported cache counter means for the
  total.
- Apply that rule in the finite decoder, the streaming decoder, and the
  outbound OpenAI-shaped projection, so one provider usage object yields one
  total wherever it is published.
- Keep the provider's own reported total as the fallback for the protocols
  that report one.

Acceptance evidence:

- One provider usage object produces one total on the finite path, on the
  streaming path, and in the outbound projection.
- The public, console, quota, and settlement consumers observe the same
  canonical counts, unchanged by this work package.

### Work package C — The observation fixture records every changed value

Intent: the fixture states the pre-correction value of every case whose
value this milestone changes.

Required changes:

- Record the pre-correction value for every case whose canonical value
  changes, not only for the reported-cache cases.
- Restore an Anthropic fixture case that carries a cache-creation counter,
  so the Anthropic creation-to-write projection and its cached total are
  asserted.

Acceptance evidence:

- The fixture's pre-correction block covers every case whose value changed,
  and the qualification test asserts each pre-correction value.
- The Anthropic creation counter is asserted somewhere in the qualification
  fixture.

## 8. Failure, cancellation, restart, contention semantics

A malformed usage frame ends the stream with the existing malformed-event
outcome; no partial body is emitted and no client response is committed
before the frame is validated. A cancellation during decoding leaves no
partial event published. These paths are unchanged by this milestone except
that the Anthropic frame that previously failed now decodes. The kernel holds
no state between frames, so a restart changes nothing.

## 9. Compatibility and migration

No schema, storage, configuration, protocol, or dependency change. Rows
written before the canonical convention keep their counters and are not
rewritten; the published boundary for the cache-read share is unchanged. The
client-facing usage payload changes only where the canonical rule says it
does: a provider usage object that carries no cache counter may gain or lose
the total, and the total is identical on the finite and streaming paths
after this milestone.

## 10. Required tests

- `rust/tests/wire_stream.rs`: an Anthropic SSE usage frame whose cache
  read exceeds its input count decodes and completes the stream; an
  OpenAI-family frame whose cache read exceeds its reported prompt count
  still fails.
- `rust/tests/wire_codecs.rs`: the finite Anthropic decoder and the
  streaming Anthropic decoder agree on the canonical usage and the total.
- `rust/tests/wire_qualification.rs`: the restored Anthropic
  cache-creation case, and a pre-correction assertion for every case whose
  value changed.
- `rust/tests/usage_accounting_consumers.rs`: the cross-protocol
  consumer agreement, extended with the total for a provider that reports
  no cache counter.

Rust tests run serial (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

Plus the narrowest focused targets:

```bash
cargo test --manifest-path rust/Cargo.toml --test wire_stream -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test wire_codecs -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test wire_qualification -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test usage_accounting_consumers -- --test-threads=1
```

## 12. Documentation updates

- `AGENTS.md`: the cache-share sentence, if the total-token rule changes
  what a reader may conclude from it.
- `architecture/deep-dive-transcoder.md`: the Anthropic usage rule in the
  streaming path, if that deep dive states the containment check.
- `CHANGELOG.md`: one `Fixed` entry for the Anthropic stream failure.

## 13. Acceptance criteria

- An Anthropic streaming usage frame whose cache read exceeds its input
  count decodes successfully and the stream completes.
- An OpenAI-family or Gemini streaming usage frame whose cache read exceeds
  its reported prompt count still fails closed.
- The finite and streaming paths publish the same canonical total for the
  same provider usage object.
- The observation fixture records the pre-correction value of every case
  this milestone changes, and an Anthropic cache-creation case is asserted.
- No dependency, configuration leaf, migration, public status code, or
  published share formula changed.

## 14. Stop conditions

Stop and report rather than improvise when: the total-token rule requires an
ADR change rather than a code change; the Anthropic rule cannot be applied
without weakening the OpenAI-family fail-closed behavior; the fix would
require a provider-transport or admission change; a second derivation of the
prompt size or the total appears in another consumer; or the work expands
into the console or the operator re-pricing path.

## 15. Closure evidence required

The closure record must carry: the exact implementation commit; the
requirement-to-evidence matrix mapping work packages A, B, and C to the
tests that pin them; the commands above with their results, labelled local
or CI; the deliberate-revert demonstration for work package A and for work
package B, each shown failing at the single point the work package claims;
the invariant, security, migration, and failure reviews; the documentation
evidence; the severity-tagged unresolved findings; the disposition; and the
registry and roadmap updates applied in the same commit.

## 16. Handoff notes

- Rust tests run serial; the whole workspace suite exceeds a single command
  window, so run it as one background command and read the target totals
  before claiming a pass.
- The Anthropic arm is the only protocol whose reported input count excludes
  the cache read. Do not generalize the containment check to it.
- Work package B changes a client-visible usage field. The closure record
  must state the before and after for a provider that reports no cache
  counter.
- Do not touch the console surfaces or the operator re-pricing path here;
  both belong to their own corrective milestones.
