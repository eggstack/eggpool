# Request Admission and Wire Milestone 012 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md

Source subsystem roadmap:

- plans/subsystems/request-admission-wire-roadmap.md#7-milestones

Repository baseline reviewed: b407ea6c0fae08702f9cf68fe039ce4570d1e70a on branch feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `7efa58bb011422ac1e5162d954d57f90361bde5a` — the canonical usage boundary cases: the Anthropic streaming validation arm, one total-token rule in the wire kernel, the three persistence points that store the reported total, and the two observation fixtures. The baseline reviewed for this milestone is `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`.

## 1. Executive finding

Both boundary cases the audit at baseline `b407ea6c` found are corrected in the wire kernel.

A valid cached Anthropic streaming response no longer fails its usage frame. The streaming usage validation required the reported prompt count to contain the cache read; that containment holds for the OpenAI-family and Gemini reports and does not hold for Anthropic, whose reported input count excludes the cache read by construction. The Anthropic arm now applies the Anthropic rule and returns without a containment check (rust/crates/eggpool-wire/src/stream.rs:1208-1216), and the OpenAI-family and Gemini arms keep the check exactly as it was. A streaming Anthropic frame whose cache read exceeds its input count decodes and the stream completes (rust/tests/wire_stream.rs:562), and a streaming OpenAI-family frame whose cache read exceeds its reported prompt count still fails as a malformed provider event (rust/tests/wire_stream.rs:595).

The total-token rule is stated once and read by every publisher. The canonical derivation derived the prompt size by zipping the uncached input with the cache read, so a provider that reported no cache counter had no prompt size and no total, and the client-facing payload lost a total the pre-correction code published. The derivation now states the rule next to the type it belongs to: the prompt is the uncached input plus the cache read, the total is that prompt plus the output, a cache counter that was not reported contributes no count of its own and stays absent on the canonical usage, and the provider's own reported total is the fallback only when the canonical inputs cannot derive one (rust/crates/eggpool-wire/src/ir.rs:887-925). The finite decoder (rust/crates/eggpool-wire/src/codecs.rs:1518), the streaming decoder and its usage accumulator (rust/crates/eggpool-wire/src/stream.rs:1171, :883), and the outbound projections (rust/crates/eggpool-wire/src/codecs.rs:1526-1533, rust/crates/eggpool-wire/src/additional_codecs.rs:1342-1345, :1393-1396, :1445-1448, rust/crates/eggpool-wire/src/stream.rs:1798, :1838) all read that one rule, and the two persistence points that store the reported total read it as well (rust/src/coordinator/finite.rs:2440, rust/src/coordinator/streaming/terminal.rs:754, rust/src/coordinator/streaming/coordinator.rs:1628).

The observation fixtures record every changed value. The M011 observation fixture recorded the pre-correction value for the three reported-cache cases only; it now records the pre-correction prompt size for the missing-fields case as well, and the Anthropic cache-creation case is asserted again (tests/fixtures/wire/compatibility-observations.json; rust/tests/wire_qualification.rs:1200-1205, :1283-1289). The committed W012 cross-surface oracle observation carried a zero total on every client projection whose upstream reports no cache counter, because the M011 derivation erased the total for exactly those cases; the pre-M011 observation at `acbb495d` carried 14 for every client projection, and the fixture now carries that value again for the three affected finite projections and for the Anthropic stream's OpenAI-shaped usage frame (tests/fixtures/wire/cross-surface-observations.json; rust/tests/wire_qualification.rs:325, :371).

No live external-provider request was performed. The evidence is a deterministic decoder, a committed oracle fixture, and stored rows.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A valid Anthropic streaming usage frame decodes and the stream completes. | rust/crates/eggpool-wire/src/stream.rs:1208-1216; rust/tests/wire_stream.rs:562-593 | pass | The frame carries 2 input tokens beside a 3-token cache read; the decoder folds the usage, the prompt size is 5, the total is 9, and the terminal evidence is the Anthropic message stop. |
| An OpenAI-family or Gemini streaming usage frame whose cache read exceeds its reported prompt count still fails closed. | rust/crates/eggpool-wire/src/stream.rs:1217-1250; rust/tests/wire_stream.rs:595-606 | pass | The containment check is unchanged for those two protocols; the regression asserts the malformed-event outcome. |
| The finite and streaming paths produce the same canonical usage and the same total for the same provider usage object. | rust/tests/wire_codecs.rs:627-712; rust/tests/usage_accounting_consumers.rs:162-250 | pass | The finite Anthropic decoder and the Anthropic stream decoder yield the same canonical usage, and the total is 12 for the cached OpenAI, Anthropic, and Gemini fixtures. |
| One total-token rule is stated once and applied by the finite decoder, the streaming decoder, and the outbound projection. | rust/crates/eggpool-wire/src/ir.rs:887-925; rust/crates/eggpool-wire/src/codecs.rs:1518; rust/crates/eggpool-wire/src/additional_codecs.rs:1548; rust/crates/eggpool-wire/src/stream.rs:1171, :883 | pass | The rule is a doc comment on the derivation that owns it; the three decoders end with one shared assignment and the three outbound projections read the derived total rather than the provider's own. |
| The persisted reported total follows the same rule on both paths. | rust/src/coordinator/finite.rs:2440-2444; rust/src/coordinator/streaming/terminal.rs:754-758; rust/src/coordinator/streaming/coordinator.rs:1628-1632 | pass | Three persistence points read the derived total, so the finite and streaming paths store the same value for the same provider usage. |
| A provider that reports no cache counter keeps a client-facing total. | rust/tests/wire_stream.rs:502-520; rust/tests/wire_codecs.rs:777-779 | pass | The OpenAI-shaped usage frame for a provider with no cache detail carries 12, and the responses projection carries the same total. |
| The observation fixture records the pre-correction value of every case this milestone changes, and the Anthropic cache-creation case is asserted. | tests/fixtures/wire/compatibility-observations.json; rust/tests/wire_qualification.rs:1200-1205, :1253-1256, :1283-1289 | pass | The pre-correction block now covers the missing-fields case, and the Anthropic creation counter projects to the canonical write counter and to the cached total. |
| The cross-surface oracle observation agrees with the corrected derivation. | tests/fixtures/wire/cross-surface-observations.json; rust/tests/wire_qualification.rs:325-368, :371-420 | pass | The three finite client projections and the Anthropic stream's OpenAI-shaped usage frame carry the restored total; the other twelve finite projections and the other four stream projections are unchanged. |
| No dependency, configuration leaf, migration, public status code, or published share formula changed. | rust/Cargo.toml and rust/Cargo.lock are unchanged; no migration was added; rust/crates/eggpool-wire/src/ir.rs:934-946 | pass | The canonical cache-read-share helper is unchanged; only the total-token derivation and the Anthropic validation arm changed. |
| The complete serial workspace suite is green at the reviewed tree. | cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1 | pass | See section 4. |
| No live provider run was performed. | The plan permits an explicit no-live-run statement. | not run | The evidence is a deterministic decoder, a committed oracle fixture, and stored rows. |

## 3. Production implementation evidence

- rust/crates/eggpool-wire/src/ir.rs:887-925 — the canonical derivation states the rule it applies: the prompt is the uncached input plus the cache read, the total is that prompt plus the output, an unreported cache counter contributes no count of its own and stays absent on the canonical usage, and the provider's own reported total is the fallback only when the canonical inputs cannot derive one. The rule is readable without a second derivation.
- rust/crates/eggpool-wire/src/stream.rs:1208-1216 — the Anthropic arm of the streaming usage validation applies the Anthropic rule and returns without a containment check. The OpenAI-family and Gemini arms are untouched.
- rust/crates/eggpool-wire/src/stream.rs:1171, :883 — the streaming decoder ends every protocol arm with one shared assignment of the derived total, and the usage accumulator recomputes the derived total when it folds a usage frame.
- rust/crates/eggpool-wire/src/codecs.rs:1518, :1526-1533 and rust/crates/eggpool-wire/src/additional_codecs.rs:1342-1345, :1393-1396, :1445-1448, :1548 — the finite decoders end with one shared assignment and the three outbound projections read the derived total rather than the provider's own.
- rust/src/coordinator/finite.rs:2440-2444, rust/src/coordinator/streaming/terminal.rs:754-758, rust/src/coordinator/streaming/coordinator.rs:1628-1632 — the persisted reported total reads the derived total on the finite path, on the streaming terminal path, and on the streaming success path.
- tests/fixtures/wire/compatibility-observations.json — the pre-correction block covers every case whose canonical value this milestone changes, and the Anthropic cache-creation case is present.
- tests/fixtures/wire/cross-surface-observations.json — the committed oracle observation carries the restored totals. The pre-M011 observation at `acbb495d` is the evidence for the restored value; the M011 observation at `ef9e8975` is the evidence that the value was lost.

## 4. Verification executed

### Commands run

All commands were run locally on branch feat/routing-exposure-provider-family-correction at the reviewed tree.

    cargo fmt --manifest-path rust/Cargo.toml --all -- --check
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
    cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
    cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test wire_stream --test wire_codecs --test wire_qualification --test usage_accounting_consumers -- --test-threads=1

Formatting, strict default Clippy, the no-default check, and the no-default Clippy passed. The library target reported 538 passed and 0 failed. The focused integration targets reported wire_codecs 12 passed, wire_qualification 16 passed, wire_stream 21 passed, and usage_accounting_consumers 3 passed, with no failure. The complete serial workspace run reported 123 test binaries, 1921 passed and 0 failed.

### Deliberate-revert evidence

Two deliberate-revert demonstrations were run against the reviewed tree. Each one reverted a single byte-exact change, ran the focused target that pins it, restored the file, and ran the focused target again. Every reverted run failed at the single point this milestone claims, every restored run passed, and every restored file was compared with its original and matched byte for byte.

**M012-A — the Anthropic arm of the streaming usage validation.** `rust/crates/eggpool-wire/src/stream.rs` was reverted to the containment check that the OpenAI-family and the Gemini arms still use, so the reported prompt count had to contain the cache read again.

    test anthropic_stream_accepts_cache_read_larger_than_input_and_completes ... FAILED
    thread 'anthropic_stream_accepts_cache_read_larger_than_input_and_completes' panicked at rust/tests/wire_stream.rs:575
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 20 filtered out

**M012-B — the prompt size in the canonical derivation.** `rust/crates/eggpool-wire/src/ir.rs` was reverted to the zip that erased the prompt size when no cache counter was reported.

    test cached_usage_normalizes_and_streams_project_without_zero_filling ... FAILED
    assertion `left == right` failed
      left: None
     right: Some(10)
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 20 filtered out

After each restoration the focused target reported `test result: ok. 1 passed; 0 failed`, and the restored file matched its original byte for byte.

### Results not verified

- The suite total comes from one complete serial run of the reviewed tree. It was not repeated to obtain a second independent total.
- No live external-provider request was performed, and no client-facing payload was observed on the wire. The client-facing evidence is the encoder output asserted by the focused tests.
- The cross-surface oracle observation is a committed fixture. Its Python generator is not part of this repository, so the restored values were set from the pre-M011 observation at `acbb495d` rather than regenerated. The values agree with the encoder output the Rust side produces.
- Rows written before the canonical convention keep their earlier input convention. This milestone changes no stored row and adds no marker, so a mixed window keeps the boundary ADR-0037 decides.

## 5. Invariant review

- A native response is still forwarded byte-identically and is never re-encoded; the change touches usage decoding and projection, not the response envelope (rust/tests/wire_qualification.rs:325-368).
- A malformed OpenAI-family or Gemini usage report still fails the attempt closed. The containment check is unchanged for those protocols (rust/crates/eggpool-wire/src/stream.rs:1217-1250; rust/tests/wire_stream.rs:595-606).
- An absent counter stays absent. The unreported cache counter contributes no count of its own to the derivation and is never written as a reported zero; the counter status still represents what was reported (rust/crates/eggpool-wire/src/ir.rs:887-925; rust/tests/wire_qualification.rs:1200-1205).
- One derivation. The prompt size, the total, the quota fold, and the cache-read share are derived once in `eggpool-wire`; the rule is a doc comment on that derivation (rust/crates/eggpool-wire/src/ir.rs:887-946).
- The wire kernel stays sans-I/O. No runtime, transport, storage, or configuration dependency entered `rust/crates/eggpool-wire/`.
- No new dependency, configuration leaf, schema migration, or public status code was added.

## 6. Failure and recovery review

- A malformed usage frame still ends the stream with the existing malformed-event outcome, and the frame is validated before the event is handed to the caller, so no partial body is emitted. The Anthropic frame that previously failed now decodes; the OpenAI-family frame that must fail still does (rust/crates/eggpool-wire/src/stream.rs:595-606).
- The kernel holds no state between frames, so a restart changes nothing and a cancellation during decoding leaves no partial event published.
- The derivation is a pure function over one usage object and cannot fail partially. The provider's own reported total remains the fallback, so a usage object the canonical inputs cannot total keeps its reported total rather than losing it.

## 7. Migration and compatibility review

No schema, storage, configuration, protocol, or dependency change. Rows written before the canonical convention keep their counters and are not rewritten, so no backfill and no per-row marker were added.

The client-facing usage payload changes exactly where the canonical rule says it does: a provider usage object that carries no cache counter regains the total the pre-correction code published. The Anthropic surface carries no total field of its own, so its wire shape is unchanged; the OpenAI-shaped projection publishes the derived total. The total is identical on the finite and streaming paths after this milestone, and the persisted reported total matches it.

## 8. Security review

No new endpoint, authority, credential path, or caller-controlled public parameter was introduced. The derivation reads counters only; no secret, prompt, raw body, or cache key is part of it. The malformed-counter path still fails closed for the two protocols whose containment rule is unchanged, and the Anthropic arm accepts only counters that are well formed. No live security exercise was performed.

## 9. Documentation and operations

The rule is documented where it is implemented, on the canonical derivation (rust/crates/eggpool-wire/src/ir.rs:887-893). The transcoder deep dive does not state the containment check, so it needed no change (architecture/deep-dive-transcoder.md). The operator-facing cache-share sentence in `AGENTS.md` states the share derivation, which this milestone does not change. No new operator command, migration procedure, or runbook recovery action was added.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The committed cross-surface oracle observation was restored by hand from the pre-M011 observation at `acbb495d`; its Python generator is not part of this repository (tests/fixtures/wire/cross-surface-observations.json). | The fixture records the corrected totals but cannot be regenerated here, so a future change to the total-token rule must be checked against this fixture by hand. | None for this milestone: the restored values match the encoder output the Rust side produces, and the pre-M011 observation is the evidence. |
| low | No live external-provider request was performed and no client-facing payload was observed on the wire. | The client-facing evidence is the encoder output asserted by the focused tests, not a live provider exchange. | Treat as an explicit evidence boundary; perform live qualification only if a future operational claim requires it. |
| low | Rows written before the canonical convention keep their earlier input convention, and there is no backfill and no per-row marker (plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md). | A window mixing pre-change and post-change rows keeps the boundary ADR-0037 decides. | None for this milestone: ADR-0037 decides the boundary. |

## 11. Roadmap disposition

Milestone 012 is closed. The Anthropic streaming usage frame decodes, the OpenAI-family and Gemini containment checks still fail closed, one total-token rule is stated in the wire kernel and read by every publisher, and the observation fixtures record every changed value. The request-admission-wire roadmap milestone row reads closed and names this record. The request-admission-wire milestone 011 record keeps its `corrective pass required` disposition for the findings this milestone does not own — the console share and the operator re-pricing boundary — because those two corrections belong to the dashboard and operations-cli subsystems and neither is closed by this milestone.

## 12. Registry updates

The M012 implementation plan is marked implemented, this closure record carries the disposition closed, the request-admission-wire roadmap milestone row reads closed and names this record, and the registry's request-admission-wire subsystem row, dependency-ready implementation row, and recently-closed row are updated in the same change set. Applied in the same change set as this registration. Beyond the implementation itself, this milestone edited the wire kernel, the two coordinator persistence points, the wire test targets, and the two observation fixtures. No other plan, roadmap, registry, or closure record was edited for this milestone.
