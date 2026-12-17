# Coordinator Lifecycle Roadmap

Status: active

Long-term references:

- `plans/000-long-term-specification.md` — §2 end-state invariants (a response the client receives means what it says) and §3 ownership boundaries.
- `plans/001-terminology-and-domain-model.md` — normative language for native preservation, transcode, admission, and attempt failure.
- `plans/002-long-term-roadmap.md` — sustaining transport hardening without changing public wire capability.
- `plans/003-planning-process.md` — interim planning, dependency, and closure rules.

Related ADRs:

- None required for the registered milestones. A milestone that changes the client-facing status surface, enables a transport capability such as response decoding, or changes the retry/failover policy crosses the ADR threshold and must re-evaluate it.

## 1. Purpose and ownership boundary

This subsystem owns EggPool's request lifecycle between admission and
finalization: the endpoint admission and execution surface in
`rust/src/coordinator/`, attempt preparation and the request-local header
discipline in `rust/src/coordinator/attempt.rs`, durable publication and its
compensation in `rust/src/coordinator/publication.rs`, terminal convergence
in `rust/src/coordinator/finalization.rs`, the streaming path in
`rust/src/coordinator/streaming/`, and the client-facing response contract —
the header set that actually reaches a client.

The boundary consumes:

- admission results and request facts from the request/admission owner;
- routing selections, claims, and quota state from the routing owner;
- provider responses and the stable typed `TransportError` categories from
  the provider transport owner;
- transcoded bodies from the wire codec owner.

It must not own:

- provider transport internals, its dependency graph, or its feature
  profile;
- wire codec semantics and the canonical wire kernel;
- routing selection, quota scoring, health, fairness, or affinity;
- admission policy, the public request surface, or the public status set;
- billing, tariff, or publication policy;
- a second retry or failover policy owner.

The request-side counterpart of a client-facing rule is consumed by the
server ingress filter (`rust/src/server/inference.rs`) and the admission path
(`rust/src/request/admission.rs`). This subsystem owns the rule; those layers
own the filter and the refusal.

## 2. Work classification

### Invariants

- Every header that reaches a client is true of the body that accompanies it.
- One attempt produces at most one provider submission and at most one client
  response, and the response is committed at most once.
- A pre-commit attempt failure stays an ordinary retryable attempt failure; a
  post-commit failure is terminal and never truncates a client stream.
- Provider bytes reach a client unchanged unless the wire codec produced the
  body.
- The typed failure vocabulary of this layer stays the only failure surface
  above it.
- No secret, prompt, raw body, header value, or credential enters diagnostics.

### Capabilities

- Finite and streaming execution over one admission, publication, and
  finalization lifecycle.
- A single client-facing response header set shared by both execution paths.
- Attempt preparation with a request-local header discipline.

### Infrastructure

- Durable publication handoff and post-commit compensation.
- The typed attempt and provider-failure vocabulary.
- M002: lossless terminal completion admission and bounded diagnostics when finalization capacity is saturated.

### Polish

- Bounded diagnostics that distinguish failure phases without message-text
  classification.
- Documentation that keeps the response contract stated beside the code that
  enforces it.

## 3. Non-goals

- No provider transport protocol support, dependency, or feature change.
- No response decoding, response compression, or content negotiation with
  providers.
- No wire codec semantics and no canonical wire kernel change.
- No routing, quota, health, fairness, or affinity change.
- No admission policy change, no new public status code, and no new error
  body shape.
- No second retry owner and no second failover policy.
- No buffering of a response that is currently streamed.

## 4. Current state

The coordinator owns the request lifecycle from admission through attempt,
durable publication, and finalization. A finite path and a streaming path
share the publication and finalization stages; the streaming path commits the
client response at its own point and then streams the body.

The client-facing response header set is decided in exactly one place:
`RESPONSE_INTERNAL_HEADERS` and `filter_response_headers` in
`rust/src/coordinator/finite.rs`, which the streaming path also calls. That
single ownership is why the response-side content-coding rule has one home
rather than two.

Two known gaps sit on either side of that boundary.

On the response side, the header set removes `content-encoding` from a
provider response without decoding the body. A provider that compresses
unprompted therefore hands a client compressed bytes labelled as the
response's documented format, and the client is the only party that can detect
it. The provider transport cannot decode: the pinned Eggfetch profile carries
no decompression feature, and the transport maps the decompression failure
kinds to a protocol failure defensively. The provider transport roadmap
records "No response decompression or `Accept-Encoding` behavior" as a
deliberate non-goal and is closed; this roadmap does not reopen it.

On the request side, `content-encoding` is neither local nor hop-by-hop in
the attempt's header sets, so a client-supplied coding claim is copied to the
provider while the body is forwarded unmodified; the ingress filter does not
list it either. The attempt module's own comment already records the
consequence. The existing header-filter test places a coding header in a map
with no body, so it passes whether or not a body was actually coded: the
current tests cannot see the disagreement.

## 5. Target architecture

One place decides what a client sees. The coordinator's response boundary is
that place, and a rule stated there is enforced for the finite and the
streaming path alike.

Content coding is a truthfulness property of the response. The coordinator
either forwards bytes with their coding truthfully declared, or it fails the
attempt closed before the response is committed. It never removes a claim it
did not satisfy, and it never satisfies a claim it did not make.

A body EggPool produced — transcoded or compacted — is identity by
construction, so its coding claim is derived from that fact rather than from a
general rule.

The request side mirrors the rule. A coding declaration EggPool did not
produce is local to the request, and a body that does not match its
declaration is refused before an attempt is prepared, so no provider is asked
to interpret bytes by a claim EggPool never made.

## 6. Dependency graph

- Hard: the client-facing response header boundary and the streaming commit
  point are established and stable.
- Interface: provider transport exposes the stable typed `TransportError`
  categories and the provider response headers; this subsystem consumes both
  and owns no transport policy.
- Interface: the wire codecs own the transcoded body; this subsystem owns the
  decision to forward provider bytes or codec bytes.
- Soft: the admission path owns the request-side refusal shape; this
  subsystem owns the rule that refusal implements.
- Operational: closure requires the focused coordinator suites, the no-default
  parity checks, and the serial workspace suite.

## 7. Milestones

### Milestone 001 — Content-coding integrity

Class: invariant

Objective:

A client never receives, and never causes, a body whose content coding is
untrue. A provider response that declares a coding other than `identity`
fails the attempt closed before the response is committed, a body EggPool
produced carries no coding claim, and a request that declares a coding its
body does not use is refused before any provider attempt.

Dependencies:

- No hard dependency; the interface dependencies in section 6 hold.
- The response-side ownership decision is recorded in this roadmap and in
  `plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md`.

Deliverable boundary:

- one enforcement point on the client-facing response boundary, shared by the
  finite and the streaming path;
- a typed pre-commit attempt failure for a coded provider response, in the
  existing failure vocabulary;
- `content-encoding` as a request-local header and an admission refusal for
  a non-identity declaration;
- focused regression coverage on both execution paths plus the admission path;
- no provider transport, wire codec, or dependency change.

User or operator value:

A provider that compresses unprompted, or a client that mislabels its own
body, produces a clear typed failure instead of a response whose body and
headers disagree. The operator sees a failed attempt with a reason rather
than a corrupted success.

Exit conditions:

- a provider response declaring a non-identity coding never reaches a client
  with that declaration removed and the body unchanged;
- the failure is pre-commit on both the finite and the streaming path, so no
  client body and no client stream is started;
- a body EggPool produced carries no coding claim and a native body with no
  claim is unchanged;
- a request declaring a non-identity coding is refused before any provider
  attempt is consumed;
- the existing header filtering, streaming commit point, and native
  byte-identity are unchanged;
- the strict Clippy, no-default parity, and serial workspace gates are green;
- the closure record states what was not verified.

Deferred work:

- decoding a coded response, which is a transport capability change and
  crosses the ADR threshold;
- content negotiation with providers, which the provider transport roadmap
  records as a non-goal;
- any change to the admission error vocabulary, which belongs to the
  admission owner.

### Milestone 002 — Finalization capacity and never-lost completion

Class: invariant

Objective:

A terminal completion the coordinator has accepted is never dropped because the in-process finalization supervisor is full. Every completed finite or streaming request either reaches durable finalization or leaves state the instance can state truthfully and reconcile; a response is never followed by a silent loss that leaves the request pending and its reservation active until restart.

Dependencies:

- No hard dependency. The finalization supervisor, the finite path, and the streaming path share one registration point; `deployment-capacity` M009 is the evidence this milestone attributes, not a dependency.

Deliverable boundary:

- lossless admission of terminal completion work under saturation, with an explicit bounded failure only when durable state cannot be written;
- server-side attribution of the pending rows observed at client concurrency 1024/1025 under `deployment-capacity` M009, without claiming a cause the evidence does not show;
- bounded, secret-free diagnostics and tests above the current 256-job capacity, including streaming completion and restart reconciliation;
- no public status code, response header, retry rule, provider transport, schema, or configuration leaf unless the evidence requires it (then stop and re-evaluate).

Identifier: `plans/implementation/coordinator-lifecycle/002-finalization-capacity-and-never-lost-completion.md`.

User or operator value:

A busy public instance does not leave completed requests stranded as pending with active reservations when terminal work arrives in a burst, and the operator can see which outcome occurred.

Exit conditions:

- the attribution work package records what caused the pending rows or states plainly what remains unproven;
- a burst exceeding supervisor capacity leaves no accepted completion dropped: every completion durably finalizes or returns its typed failure and no request remains pending solely because of job-map saturation;
- finite and streaming paths tested, restart reconciliation unchanged, strict Clippy, no-default parity, and the serial suite pass;
- the closure record states what was not verified.

Deferred work:

- a durable finalization queue or cross-process ownership, which is an architecture/storage decision and needs its own accepted record;
- runtime flavor, transport ceiling, or SQLite connection changes, which remain evidence-gated under ADR-0039 and ADR-0040;
- admission refusal for a bounded publication queue, owned by another subsystem.

## 8. Cross-cutting requirements

Storage/migration: none. The milestone stores nothing and migrates nothing.

Protocol/compatibility: the client-facing header set gains no member and
loses none; a false coding claim becomes a failure instead of a silent
mismatch. Native response bodies stay byte-identical.

Security: no header value, body fragment, credential, or prompt enters
diagnostics, closure evidence, or a failure message.

Concurrency/cancellation/recovery: the enforcement is a synchronous check on
the provider response, before commit. It introduces no lock, no task, and no
buffered copy of the body, and it does not change which attempts are retried
or how a cancellation drains.

Observability: a coded response is an ordinary attempt failure and carries
the existing typed failure category; no new per-request high-cardinality
label is introduced.

Performance: the check reads one header name and one header value; it never
touches the body.

Documentation/operations: this roadmap's ownership boundary and the
architecture deep dive that describes response filtering carry the rule
beside the code that enforces it.

## 9. Verification strategy

The milestone extends the existing coordinator fixtures rather than inventing
a parallel harness: a finite case and a streaming case in which a provider
returns a coded response, an admission case in which a client declares a
coding its body does not use, and the existing header-filter target, which
today cannot see the disagreement because it has no body.

Required proof includes: the typed failure and no client body on the finite
path; the same failure before the commit on the streaming path, with no
client stream started; a transcoded body carrying no coding claim; a native
body unchanged; the inbound refusal consuming no provider attempt; and the
focused coordinator, wire, and admission suites plus the no-default parity
checks and the serial workspace suite.

## 10. Risks and decision points

- If enforcing the rule on the streaming path would move the commit point or
  buffer a streamed body, stop: the failure must be pre-commit and the body
  must stay streamed.
- If the typed failure vocabulary cannot express a coded-response failure
  without a new public status code, stop and report rather than inventing a
  status.
- If a future milestone wants to decode a coded response rather than fail
  closed, that is a transport capability change, it crosses the ADR
  threshold, and it is not this roadmap's work.
- If the request-side refusal needs an error shape the admission path does
  not already own, stop: the refusal vocabulary belongs to the admission
  owner, and this milestone may only consume it.
- If the enforcement cannot be placed on the shared client-facing response
  boundary without duplicating the rule in two layers, stop: one owner, one
  rule.

## 11. Completion definition

Milestone 001 is closed through `plans/closure/coordinator-lifecycle/001-status.md`;
the client-facing header
truthfulness invariant qualified on both the finite and the streaming path;
the request-side counterpart qualified at admission; and no provider
transport, wire codec, dependency, or configuration change.

## 12. Milestone status

| Milestone | Status | Implementation plan | Closure record | Blockers |
|---|---|---|---|---|
| 001 — Content-coding integrity | closed | `plans/implementation/coordinator-lifecycle/001-content-coding-integrity.md` | `plans/closure/coordinator-lifecycle/001-status.md` | none. Implemented and closed at baseline `ef9e8975`. |
| 002 — Finalization capacity and never-lost completion | closed | `plans/implementation/coordinator-lifecycle/002-finalization-capacity-and-never-lost-completion.md` | `plans/closure/coordinator-lifecycle/002-status.md` | none. |
