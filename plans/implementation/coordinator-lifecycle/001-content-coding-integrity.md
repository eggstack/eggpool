# Coordinator Lifecycle Milestone 001 — Content-coding integrity

Status: implemented

Repository baseline: `5628614ad3530d7fb60e964ab8220c523a1da8a8`

Source roadmap:

- `plans/subsystems/coordinator-lifecycle-roadmap.md#7-milestones`

Long-term requirements:

- `plans/000-long-term-specification.md` — §2 end-state invariants (a response the client receives means what it says), §3 ownership boundaries
- `plans/001-terminology-and-domain-model.md` — normative language for native preservation, transcode, and admission
- `plans/002-long-term-roadmap.md` — sustaining transport hardening without changing public wire capability

Applicable ADRs:

- None required. The invariant itself adds no protocol, key, or stored state,
  and the ownership decision is a roadmap boundary rather than a durable
  cross-milestone contract. Stop for an ADR if the chosen mechanism would add
  a public status code, a configuration leaf, or a new transport capability
  such as response decoding.

Primary class: invariant

## 1. Objective

A client never receives, and never causes, a body whose content coding is
untrue: a response either carries bytes in the coding it declares or the
attempt fails closed before the response is committed, and a request either
carries bytes in the coding it declares or is refused before a provider
attempt.

## 2. Why this milestone is ready

The ownership decision that blocked this milestone is recorded. The
`coordinator-lifecycle` roadmap owns the client-facing response contract, and
the enforcement point is the boundary that already owns the client-facing
header set: `filter_response_headers`
(`rust/src/coordinator/finite.rs:2681`), which the streaming path already
calls (`rust/src/coordinator/streaming/coordinator.rs:1659`). One owner, one
rule, one place.

Nothing else blocks the milestone. The inbound half needs no decision: the
admission path already owns the request-side refusal vocabulary, and
`content-encoding` is already request-local in intent
(`rust/src/coordinator/attempt.rs:631`–`:636` says so). No dependency is
missing, no other milestone must close first, and the change needs no new
dependency, configuration leaf, schema, or public status code.

## 3. Current implementation evidence

**The response path removes the coding claim without decoding the body.**
`RESPONSE_INTERNAL_HEADERS` in `rust/src/coordinator/finite.rs:2671`–`:2679`
contains `content-encoding` (`:2675`), and `filter_response_headers`
(`:2681`) drops every name in that list. The streaming path reuses the same
function at `rust/src/coordinator/streaming/coordinator.rs:1659`. Nothing on
either path inspects the value, and nothing decodes the body.

**The pinned transport cannot decode.** `rust/Cargo.toml:75`–`:78` pins
`eggfetch-core = "=0.4.1"` with `native-http1` and `tls-rustls` only.
`rust/src/providers/transport.rs:1095`–`:1100` maps
`Decompression`, `UnsupportedContentEncoding`, `DecodedBodyTooLarge`, and
`DecompressionRatioExceeded` to a protocol failure, and the comment there
says those features are disabled but kept as defensive cases.

**The request path forwards a coding claim it did not produce.**
`accept-encoding` is request-local (`rust/src/coordinator/attempt.rs:622`–`
:639`, entry at `:636`) with a comment at `:631`–`:636` that already states
the consequence: the response path strips `content-encoding`, so a client
would parse compressed bytes as its documented format. `content-encoding`
itself is in neither `LOCAL_HEADERS` nor `HOP_BY_HOP_HEADERS`
(`:610`–`:621`), so `add_forwarded_headers` (`:641`) copies a
client-supplied coding claim to the provider while the body is forwarded
unmodified. The ingress filter lists fourteen blocked names
(`rust/src/server/inference.rs:540`–`:556`) and does not include it, and the
admitted body is parsed as JSON with no coding inspection
(`rust/src/request/admission.rs:592`).

**The tests cannot see the disagreement.**
`rust/tests/coordinator_c007.rs:993`–`:1030` places
`content-encoding: gzip` in a header map with no body and asserts the name is
absent from the filtered set; the test passes whether or not a body was
actually coded. `rust/src/coordinator/attempt.rs:840`–`:855` asserts
`accept-encoding` is not forwarded, and states in its comment that the
response path would mislead a client, but no test drives a coded response.

**Reachability.** A provider is never asked to compress, because
`accept-encoding` is never forwarded. The defect is therefore reachable only
through a provider that compresses without being asked, or through a client
that declares a coding the body does not use. Both are exactly the cases a
fail-closed boundary exists for, and neither is detected today.

## 4. Invariants that must not regress

- The client-facing response body is never re-encoded, buffered differently,
  or truncated by this correction.
- A native response stays byte-identical; a transcoded response is still
  produced by the codec, not by a pass-through of provider bytes.
- `content-length` handling, hop-by-hop filtering, and the existing internal
  header removals are unchanged.
- The admission path keeps its existing error shapes; no new public status,
  schema, or body format is introduced.
- No configuration leaf, no new dependency, and no transport decoding feature
  is enabled.
- Streaming still commits at the same point; a pre-commit failure remains a
  retryable attempt failure and never a truncated client stream.
- No header value, body fragment, or credential enters diagnostics.

## 5. Scope

### In scope

- The inbound treatment of a client-declared `content-encoding`.
- The outbound treatment of a provider-declared `content-encoding`.
- The enforcement point for the outbound half, and the ownership decision
  that precedes it.
- Regression tests that assert header and body agree.

### Explicitly out of scope

- Enabling response decoding, compressing responses, or negotiating codings
  with providers.
- Changing `accept-encoding`'s request-local status.
- Any change to provider transport's dependency, feature set, or protocol
  support.
- Client-side error wording beyond the existing typed refusals.

## 6. Required production changes

- Inbound: `content-encoding` becomes a local header. A request whose
  declared coding is present and not `identity` is refused with the existing
  admission error shape before any provider attempt, or is decoded; it is
  never forwarded as a claim while the body is unchanged.
- Outbound: a response the provider declared as coded is never handed to a
  client with the declaration removed. Either the attempt fails closed with
  the existing typed transport or provider-failure vocabulary before the
  response is committed, or the bytes are forwarded with their coding
  truthfully declared. Removing the claim from a body EggPool did not decode
  and did not re-encode is forbidden.
- Where EggPool re-encodes — a transcoded or compacted body — the body is
  identity, and the header is removed only on that path, from that fact.
- One owner decides the enforcement point and states the rule once; the other
  layer may keep a defense-in-depth check, but not a second rule.

## 7. Ordered work packages

### Work package A — The response-side owner (recorded)

Intent:

The response half has one owner before any code moves.

Required changes:

The `coordinator-lifecycle` roadmap owns the client-facing response
contract. The enforcement point is the boundary that already owns the
client-facing header set — `filter_response_headers`
(`rust/src/coordinator/finite.rs:2681`), which the streaming path already
calls — and the rule is stated once there. Provider transport keeps its
recorded non-goal: `plans/subsystems/provider-transport-roadmap.md:78`
retains "No response decompression or `Accept-Encoding` behavior", and that
closed roadmap is not reopened.

Acceptance evidence:

- `plans/subsystems/coordinator-lifecycle-roadmap.md` exists and its
  ownership boundary names the enforcement point.
- This plan's status moved from `blocked` to `ready` in the same change that
  recorded the decision.

### Work package B — An inbound coding claim is local and refused

Intent:

EggPool never asks a provider to interpret bytes by a declaration EggPool did
not produce.

Required changes:

Add `content-encoding` to the local set at the ingress filter and at the
attempt's forwarded-header filter, and refuse a non-identity value with the
existing admission error shape before the attempt is prepared.

Acceptance evidence:

- A request test asserting `content-encoding: gzip` on an identity body is
  refused, and that the refusal consumes no provider attempt.
- A forwarded-header test asserting the name is not copied upstream, beside
  the existing `accept-encoding` test.
- A test asserting an absent or `identity` value is admitted unchanged.

### Work package C — An outbound coding claim is truthful or the attempt fails

Intent:

No client receives compressed bytes labelled as JSON, or identity bytes
labelled as gzip.

Required changes:

Enforce the invariant at the owner named in work package A, on both the
finite and the streaming path, before either path commits the response to the
client. A provider response that declares a coding other than `identity` is
an ordinary attempt failure in the existing typed vocabulary, so the existing
retry and failover policy still decides whether another account or provider
is tried. A body EggPool produced — transcoded or compacted — is identity, so
its coding claim is removed from that fact and not from a general rule. Keep
the removal for bodies EggPool produced. Do not add a decoder.

Acceptance evidence:

- A finite test asserting a provider response carrying a non-identity
  `content-encoding` produces the typed failure and no client body.
- A streaming test asserting the same failure occurs before the response is
  committed, so no client stream starts.
- A test asserting a body EggPool re-encoded carries no coding claim, and a
  native body with no coding claim is unchanged.

### Work package D — Gates and records

Intent:

The correction is verified and recorded.

Required changes:

Run the focused targets and the full serial suite, and record the commands
actually run in the closure record.

Acceptance evidence:

- `fmt --check`, strict Clippy, the full serial workspace suite, and
  no-default check and clippy parity.

## 8. Failure, cancellation, restart, contention semantics

- A refused inbound coding fails before admission completes; it holds no
  generation lease beyond the one it already acquired and reserves no
  provider attempt.
- A coded response fails as an ordinary attempt failure, so the existing
  retry and failover policy decides whether another account or provider is
  tried. A retried attempt must not reuse the coded response's bytes.
- Streaming: the failure happens before the response is committed, so no
  client stream is started and no partial body is delivered.
- A restart changes nothing; there is no stored state.

## 9. Compatibility and migration

No schema, migration, configuration, or storage change. A client that
currently sends a false coding claim starts receiving a refusal; that is the
correction. A provider that compresses unprompted starts producing a typed
failure instead of an unparseable success; that is also the correction. No
public status code, error body, or header set is added.

## 10. Required tests

- `rust/tests/coordinator_c007.rs`: the existing header-filter test gains a
  body, and a new test asserts header and body agree.
- `rust/src/coordinator/attempt.rs` unit tests: forwarding and ingress
  blocking of the coding claim.
- A finite and a streaming test for a coded provider response.
- `rust/tests/server_transport.rs` or the inference target for the inbound
  refusal over a real socket.

Serial: `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test coordinator_c007 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
```

## 12. Documentation updates

- The owning roadmap's ownership boundary, once work package A lands.
- The architecture deep dive that describes response filtering, so the rule
  is stated beside the filter it governs.
- No operator document changes: no configuration, route, or response shape
  changes.

## 13. Acceptance criteria

- A request declaring a non-identity coding on an identity body is refused
  before any provider attempt.
- A provider response declaring a non-identity coding never reaches a client
  with that declaration removed and the body unchanged.
- A body EggPool produced carries no coding claim.
- The existing header filtering, streaming commit point, and native
  byte-identity are unchanged.

## 14. Stop conditions

Stop and report rather than improvise when:

- work package A cannot name an owner for the response half;
- the chosen mechanism would enable response decoding, add a dependency, or
  add a public status code;
- the correction would change the streaming commit point or buffer a
  response that is currently streamed;
- the fix grows into provider transport's protocol support or into content
  negotiation with providers.

## 15. Closure evidence required

- The ownership decision, cited.
- The inbound refusal test and the outbound typed-failure tests, each shown
  failing on a deliberate revert (the response test fails once the removal is
  restored).
- A statement that no live compressing provider was exercised, or evidence
  from one.
- The gate results, with the commands actually run.

## 16. Handoff notes

- Do not start at work package B and leave C undone: forwarding news of half
  the invariant is worse than the current state, because it would suggest the
  boundary is enforced.
- The existing comment at `rust/src/coordinator/attempt.rs:631`–`:636` already
  describes this defect. Correct it in the same change rather than leaving a
  second, stale account beside the fix.
- Rust tests are serial.
