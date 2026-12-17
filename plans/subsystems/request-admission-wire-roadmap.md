# Request Admission and Wire Roadmap

Status: active

Long-term references:

- `plans/000-long-term-specification.md` — bounded generation-owned request admission, thin HTTP adapters, and secret-free resource handling.
- `plans/001-terminology-and-domain-model.md` — generation, lease, admission, and request-lifecycle ownership.
- `plans/002-long-term-roadmap.md#phase-1--transport-and-admission-hardening-sustaining` — sustaining transport/admission hardening without changing public wire capability.
- `plans/003-planning-process.md` — dependency, handoff, and closure rules.

Related ADRs:

- None required for Milestone 001. The milestone preserves the existing durable ownership decision: EggServe owns downstream H1 transport, while EggPool owns generation-specific application admission. It adds no public configuration key, protocol, storage schema, or reload/restart boundary.

## 1. Purpose and ownership boundary

This subsystem owns the bounded client-request admission path between EggPool's HTTP adapter and its canonical request/wire machinery. The current authority spans `rust/src/server/middleware.rs`, `rust/src/request/`, and the single production endpoint boundary in `rust/src/coordinator/endpoints.rs`.

It consumes:

- EggServe for downstream HTTP/1 parsing, request-body streaming, transport deadlines, framing, and connection lifecycle;
- `RuntimeManager` / `GenerationLease` for the live generation and that generation's `server.max_request_body_bytes`;
- Axum only as the HTTP adapter that carries the bounded body into the coordinator;
- request admission and wire code for one bounded parse, semantic validation, native preservation, and provider adaptation.

It must not own provider retries/finalization, account/model routing, provider transport, EggServe connection implementation, SQLite lifecycle, or public model/wire semantics.

The body-size limit remains generation-owned. Process-local raw-body memory admission is a defense-in-depth resource invariant above that semantic limit, not a replacement configuration authority.

## 2. Work classification

### Invariants

- Every inference route acquires one generation lease before application body admission and uses that generation's live `server.max_request_body_bytes`.
- A request whose declared or observed body exceeds the live generation limit is rejected before coordinator execution.
- Concurrent buffered inference request bodies have an explicit process-local aggregate raw-byte bound; the 1024 EggServe request concurrency ceiling is not allowed to multiply the per-request body ceiling without a second bound.
- Resource reservations are RAII-owned and released on success, rejection, cancellation, disconnect, panic unwinding, and endpoint completion; no permit/resource leak survives a dropped request future.
- Native request preservation, one-parse admission, compact admission, and finite/streaming routing semantics remain unchanged.
- Credentials, prompts, raw bodies, and request content never enter diagnostics, persistence, or resource-admission evidence.
- The 1 GiB EggServe transport/Tower hard ceiling remains unchanged and above the generation-owned live application limit.

### Capabilities

- Existing Chat Completions, Messages, Responses, and Responses Compact request handling.
- Existing live reload of `server.max_request_body_bytes`.
- Existing finite and streaming inference behavior and OpenAI/Codex compatibility.

Milestone 001 adds no new user-visible inference capability.

### Infrastructure

- A process-local weighted raw-body reservation primitive used by the inference admission middleware.
- Early `Content-Length` preflight against the generation-owned live limit.
- Bounded reservation for bodies without a trustworthy known length.
- A downstream request-body read deadline appropriate to LAN/local proxy operation rather than model-inference duration.
- Focused real-socket contention, cancellation, and recovery guards.

### Polish

- Clear architecture documentation separating transport ceiling, live per-request limit, aggregate raw-body memory admission, and downstream upload deadline.
- Stable, secret-free test evidence for the resource bound.

## 3. Non-goals

- No change to EggServe ownership, crate selection, feature flags, static serving, parser implementation, or the completed server-transport M001 integration.
- No new public `server.*` configuration key in Milestone 001.
- No reduction of the existing maximum accepted `server.max_request_body_bytes` value (1 GiB).
- No streaming JSON parser, tempfile/spool-to-disk request path, mmap body store, or provider-body streaming redesign.
- No change to canonical IR, request semantics, model selection, retry policy, provider timeout policy, or response streaming.
- No global worker pool, new Tokio runtime, broad queue, or general-purpose memory allocator/accounting framework.
- No exact RSS claim: the aggregate guard bounds retained raw request bytes, not allocator/serde tree overhead.
- No physical-SBC performance campaign unless correctness evidence exposes a target-class regression that cannot be characterized on loopback.

## 4. Current state

At repository baseline `04f447a4fa459385fddd58ac2cd58f29320725b5`:

- `rust/src/server/middleware.rs::admit_inference_body` acquires the active generation lease, reads that generation's `server.max_request_body_bytes`, then uses `Limited::new(body, limit).collect().await`. The body is therefore bounded per request but fully materialized as `Bytes` before the handler.
- The default live limit is 10 MiB and validation permits values up to 1 GiB. The field remains live-reloadable through `rust/src/config_reload_policy.rs`.
- `rust/src/server/mod.rs::eggserve_runtime_config` independently retains a 1 GiB transport/Tower ceiling and allows up to 1024 connections / 1024 in-flight service calls.
- There is no aggregate application body-buffer budget. The theoretical raw-body exposure can therefore scale with concurrent request count rather than with one explicit process resource bound.
- Known oversized `Content-Length` requests currently cross into body collection before the application limit rejects them; the middleware does not preflight the declared length.
- EggServe's production `body_read_timeout` is currently 24 hours, intentionally paired historically with the long handler budget. Upstream defines this timeout as a downstream request-body read deadline, so it is not provider/model execution policy and does not need the 24-hour value.
- `rust/src/coordinator/endpoints.rs` parses the already bounded `Bytes` once and preserves that backing allocation for native dispatch when possible. Public `FiniteRequest` and `StreamRequest` compatibility shapes must not be changed merely to carry a server resource token.
- Server transport M001 is closed on EggServe 0.4.0 with real-socket framing/body-limit/shutdown coverage. This roadmap consumes that stable interface; it does not reopen it.

## 5. Target architecture

```text
EggServe H1 transport
  hard body ceiling = 1 GiB
  downstream body-read deadline = bounded upload window
        |
        v
Axum auth
        |
        v
acquire GenerationLease
        |
        +--> live_limit = generation.config.server.max_request_body_bytes
        |
        +--> Content-Length known and > live_limit
        |       -> 413 before body collection
        |
        +--> raw-body budget reservation
        |       known length -> reserve declared bytes
        |       unknown/chunked -> reserve live_limit
        |       process effective ceiling -> max(64 MiB, live_limit)
        |       unavailable -> bounded overload rejection; never spin
        |
        v
Limited(body, live_limit).collect()
        |
        v
handler retains reservation through endpoint execution / stream handoff
        |
        v
coordinator one-parse admission -> routing/provider execution
        |
        v
reservation Drop -> process raw-body budget released
```

The aggregate budget is intentionally process-local and internal. A live increase of the generation limit may raise the effective raw-body ceiling enough to admit one request at that configured size; a live decrease does not revoke already-admitted requests, and new requests fail closed until existing reservations fall beneath the new effective ceiling.

The initial internal floor is 64 MiB. Thus the default 10 MiB live limit permits a bounded small number of full-size/unknown-length bodies while ordinary known small requests reserve only their declared size. When an operator deliberately raises the per-request limit above 64 MiB, the effective aggregate ceiling becomes that live limit rather than silently making the configured maximum impossible.

## 6. Dependency graph

```text
Server transport M001 — EggServe 0.4.0 direct Tower runtime (closed)
        |
        | interface: stable streaming body + timeout + abandoned-body behavior
        v
Request-admission-wire M001 — body resource admission hardening
        |
        +-- hard: existing generation-owned live body limit (satisfied)
        +-- interface: coordinator one-parse Bytes boundary (stable)
        `-- soft: future broader request/wire milestones
```

Milestone 001 is closed with its required implementation, real-socket, default,
no-default, tooling, and hosted verification evidence recorded in the closure
status file.

M007 has no hard dependency; it is a local transport-robustness correction
set and is now closed. M008 had a hard dependency on the acceptance of
`plans/adrs/ADR-0003-remote-compaction-capability-contract.md`, because the
milestone implements a public compatibility contract and the decision about
what that contract is is the ADR. The ADR is accepted and M008 is now closed.

M013 has no hard dependency. It consumes the closed M001 resource-admission
primitive, the shipped per-principal admission limiter, and the resolved
capacity posture, and it changes no wire, protocol, or generation ownership.

## 7. Milestones

### Milestone 001 — Inference body resource admission hardening

Class: invariant

Objective: bound concurrent retained raw inference request bytes independently of EggServe request concurrency, reject declared oversize bodies before collection, and replace the 24-hour downstream upload deadline with a bounded LAN-appropriate value while preserving existing application/wire semantics.

Dependencies:

- Server transport M001: interface, closed/stable.
- Existing generation lease and live body-limit contract: hard, satisfied.
- Coordinator one-parse request boundary: interface, stable.

Deliverable boundary:

- one narrow process-local body-budget primitive with RAII reservations and no new dependency;
- middleware preflight/reservation integration for all four inference routes;
- explicit overload/cancellation/recovery semantics;
- production downstream body-read timeout reduced to five minutes while the 24-hour handler budget remains untouched;
- focused unit/real-socket tests for known-length, chunked/unknown, contention, cancellation, live-limit changes, and recovery;
- architecture/current-authority documentation.

User or operator value: large or slow client uploads cannot multiply into unbounded raw-body memory pressure simply because the transport admits many concurrent requests; oversized declared requests are rejected without needlessly receiving their body; slow uploads release transport/application resources on a bounded timescale.

Exit conditions:

- all four inference routes share the hardened middleware path;
- default effective aggregate raw-body ceiling is 64 MiB and is never below the active generation's live per-request body limit;
- known declared lengths reserve only their declared bytes and receive 413 before collection when above the generation limit;
- unknown/chunked bodies reserve the full live per-request limit before collection, preventing incremental weighted-budget deadlock;
- aggregate budget exhaustion has deterministic bounded behavior, does not read/retain the rejected body, and does not poison the listener;
- every reservation is released on all terminal/cancellation paths;
- live limit increase/decrease semantics are explicitly tested without changing reload classification;
- downstream request-body timeout is five minutes; model/provider handler timeout remains 24 hours;
- no public config/schema/dependency change and no public request/wire compatibility regression;
- closure record accepted.

Deferred work:

- configurable aggregate-memory budgets, adaptive budgets from machine RAM/cgroups, disk spooling, or streaming JSON parsing require separate capability/design work if real workloads justify them.
- exact serde/allocator amplification accounting is not part of this milestone.

### Milestone 007 — Terminal detail scrubbing and transport robustness corrections

Class: invariant

Objective:

Make the persisted terminal error detail actually free of secret material,
and close two transport-input parsing defects that accept malformed values as
valid.

Dependencies:

- None. Each defect is local, deterministic, and needs no schema, dependency,
  or physical target.

Deliverable boundary:

- The sanitizer applied before a terminal detail is persisted removes
  credential-shaped material, on every write path, without changing the
  client-visible error text.
- The retry-after HTTP-date parser rejects out-of-range clock fields and
  falls back rather than erroring.
- The authorization scheme token is matched case-insensitively, with the
  credential comparison and the loopback exemption unchanged.

User or operator value:

An upstream that echoes a credential does not cause that credential to be
persisted, and a client that sends a correct credential with an unusual
authorization scheme is not rejected.

Exit conditions:

- A credential-shaped value does not survive the persisted terminal detail.
- An ordinary diagnostic detail survives redaction substantially intact.
- A malformed retry-after date falls back instead of producing a negative
  offset.
- No public HTTP contract, admission rule, or config classification changes.
- Default and no-default workspace qualification passes.

Deferred work:

- Scrubbing durable history written before this milestone, which is a
  separate operator-facing decision.

### Milestone 008 — Remote compaction capability contract

Class: capability

Objective:

Give the public `POST /v1/responses/compact` endpoint a defined capability
contract: an explicit, typed failure when no eligible provider surface
advertises remote compaction, and operator-facing documentation that states
the requirement plainly.

Dependencies:

- Hard: ADR-0003 accepted. The milestone implements a public compatibility
  contract, and the decision about what that contract is is the ADR.
- No other hard dependency. The endpoint, its admission path, its wire
  capability surface, and its compatibility suite already exist.

Deliverable boundary:

- A compact request that finds no capable provider surface returns a
  distinguishable outcome that creates no provider attempt, no quota
  reservation, and no durable attribution row.
- The outcome body carries no account-identifying, credential, or request
  body material.
- The API reference states the capability contract and names the
  configuration keys an operator must set.
- A guard keeps the bundled provider profile asset free of a remote
  compaction capability claim.
- The compact admission rules, the compact compatibility suite, and the
  intentional finite-only asymmetry between the finite and streaming contexts
  are unchanged.

User or operator value:

An operator who calls the compact endpoint learns that the installation has
no remote compaction capability, instead of seeing a generic selection
failure, and knows which configuration to set.

Exit conditions:

- The capability outcome is distinguishable from an ordinary selection
  failure.
- A configured capable surface still reaches the upstream.
- The bundled provider profile asset advertises no remote compaction
  capability.
- The release documentation validation passes.
- Default and no-default workspace qualification passes.

Deferred work:

- A bundled provider opt-in, which requires first-party evidence and its own
  decision.
- Remote compaction version 2, which stays unsupported.

### Milestone 009 — Terminal detail redaction coverage correction

Class: invariant

Objective:

Make the terminal-detail redaction projection's documented coverage match its
actual behavior, and close the classes of credential-shaped material the
projection did not cover.

Dependencies:

- None. This is a corrective pass over Milestone 007; the durable schema, the
  wire contract, and the transport-robustness work are unchanged.

Deliverable boundary:

- A labeled credential is redacted in the JSON spelling as well as the
  unquoted spelling.
- A standalone credential scheme word — `bearer`, `basic`, `token`, `digest`
  — is redacted.
- A URL authority carrying userinfo credentials is redacted, consistently with
  the repository's other redactor.
- A vendor token prefix is matched case-insensitively.
- The ordinary-diagnostic detail still survives substantially intact.

User or operator value:

The guard that keeps credentials out of the persisted terminal detail covers
the spellings an upstream actually uses.

Exit conditions:

- A redaction test asserts the exact redacted output for each class and that
  the removed secret is absent from the persisted row.
- A redaction test asserts that ordinary URLs, a `mailto:` fragment, a bare
  `word@word`, and compound identifiers survive byte-identically.
- Default and no-default workspace suites pass.

Deferred work:

- Scrubbing durable history written before this milestone, which is a
  separate operator-facing decision.

### Milestone 011 — Canonical usage cache accounting

Class: invariant

Objective:

One token-accounting convention, stated once and derived once, so the quota
window, settlement, the console's cache telemetry, and the published cache
read share agree with each other for every protocol.

Dependencies:

- Hard: an accepted ADR that decides the canonical convention, each
  consumer's derivation, the projection onto each target protocol, and the
  treatment of rows written before the change. No code dependency. The
  repository currently carries four incompatible derivations, and choosing
  between them changes charged amounts and published figures.

Deliverable boundary:

- `CanonicalUsage` states its convention and every codec writes it, including
  Gemini's `cachedContentTokenCount` cache read.
- One derivation serves quota, settlement, the public share, and console
  telemetry; no consumer re-derives a cached or uncached count.
- A transcoded response carries the target protocol's own usage convention; a
  native response stays byte-identical.
- The tariff, budget admission, public windows, and disclosure boundary are
  unchanged.

User or operator value:

A member is charged once for a cached prompt, whichever protocol answered, and
the published cache read share means the same thing for every provider.

Exit conditions:

- A per-protocol codec test asserts the canonical counters and status,
  including a Gemini response that reports cached content.
- One table across the protocols shows the four consumers agreeing.
- An unreported counter stays absent and is never billed as zero.
- Default and no-default workspace suites pass.

Deferred work:

- Backfilling stored rows. The record decides whether a marker or a stated
  boundary is used; nothing is rewritten in place.
### Milestone 012 — Canonical usage boundary cases

Class: invariant

Objective:

Two boundary cases of the canonical usage convention, corrected so that a
valid Anthropic streaming response never fails a stream and that one
total-token rule applies to every protocol.

Dependencies:

- Hard: none. ADR-0037 is accepted and decides both points. This milestone
  corrects the code to that decision; it does not reopen the record.
- Soft: the dashboard corrective milestone, which owns the console share, and
  the operations-cli corrective milestone, which owns the operator re-pricing
  boundary. Neither is a precondition for this one.

Deliverable boundary:

- The Anthropic branch of the streaming usage validation applies the
  Anthropic rule, in which the reported input count already excludes the
  cache read; the OpenAI-family and Gemini containment checks are unchanged.
- One total-token rule is stated on the canonical type and read by the finite
  decoder, the streaming decoder, and the outbound projection.
- The observation fixture records the pre-correction value of every case
  whose value changes, and the Anthropic cache-creation case is asserted.

User or operator value:

A cached Anthropic stream completes instead of failing, and a provider that
reports no cache counter still returns a total.

Exit conditions:

- A streaming Anthropic frame whose cache read exceeds its input count
  decodes and completes the stream.
- An OpenAI-family or Gemini frame whose cache read exceeds its reported
  prompt count still fails closed.
- The finite and streaming paths publish the same canonical total for the
  same provider usage object.
- The observation fixture covers every changed value, and the Anthropic
  creation counter is asserted.
- Default and no-default workspace suites pass.

Deferred work:

- Nothing from M011 is reopened by this milestone. The console share and the
  operator re-pricing boundary belong to their own corrective milestones.

### Milestone 013 — Principal-scoped raw-body admission

Class: invariant

Objective: bound each attributed principal’s retained admission bytes under a
declared public posture, while retaining a separate finite process-wide bound.
Global exhaustion can still refuse any principal; unattributed traffic shares
a bounded fallback identity.

Dependencies: M001 and `deployment-capacity` M001 (hard, closed).
`deployment-capacity` M008 is independent and owns its own sizing diagnostic.

Deliverable boundary: a code-owned public aggregate ceiling and bounded
principal accounting including internal selector reservations, with defined
refusals and exact release; no new configuration leaf. Declared public uses
a 512 MiB aggregate ceiling and a 64 MiB per-user ceiling; the independent
live per-request maximum does not guarantee admission.
`local` and `inherit` retain existing behavior and transport ceilings.

User or operator value: one attributed member is bounded by its share instead
of monopolizing all public admission bytes, subject to global contention.

Exit conditions: separate principal and global exhaustion are tested, including
resource refusals below the configured request maximum; accounting remains
bounded and releases on all termination paths; selector requests and reload
are covered; local and inherited behavior remain unchanged.

Deferred work: runtime and downstream transport concurrency belongs to
`deployment-capacity` M009 and ADR-0039; queueing and overflow belong to
`routing-policy-capacity` M003.

### Milestone 014 — M013 closure citation correction

Class: infrastructure

Objective: the M013 closure record's three source citations name the code they
describe, and the record is held to the closure-citation guard.

Dependencies: M013 (hard, closed). No other milestone declares it.

Deliverable boundary: the three citations and the identifiers beside them, the
record's entry in the closure-citation guard, three append-only symbol anchors,
row 14, and the registry rows. No budget, refusal, gate, release, or protocol
behavior changes.

User or operator value: a reviewer who follows a citation reaches the code the
record describes instead of a neighboring block.

Exit conditions: each cited line contains the symbol the record names; the
guard fails when a cited line stops containing it and passes on the corrected
record; the record keeps its `closed` disposition and sections 1 through 12.

Deferred work: none.

## 11. Completion definition

M001 is closed on its recorded body-admission evidence. M002–M005 are closed on the extraction, fidelity/provenance, and cleanup evidence recorded in their closure files. Explicit user direction reopened the roadmap for M006, the bounded external semantic-producer consumer contract. M006 now preserves EggPool behavior while exposing a source-neutral canonical origin, consumer-oriented encode/options seam, bounded completed-tool-call accumulation, source-isolated consumer evidence, and immutable downstream pin `f05b18b7358d9a4125d1e20c491151eec265e403`; the roadmap is closed again.

The roadmap reopened again on repository evidence gathered at baseline `e6822d8f78`. The terminal detail sanitizer bounds length and character set but does not remove secret-shaped material before the value is persisted; the retry-after HTTP-date parser validates its clock fields with an upper bound only, so a negative value is accepted; and the authorization scheme token is matched case-sensitively. Separately, the public remote compaction endpoint is fully implemented, tested, and documented, but no provider surface advertises the capability, so a real request cannot reach a capable upstream and fails indistinguishably from an ordinary selection failure. M007 and M008 address these. M008 is now closed: ADR-0003 is accepted, and a compact request against an installation with no eligible provider surface returns a typed capability outcome that consumes no provider attempt, while the ordinary selection failure stays distinguishable. The historical M001–M006 records remain closed and immutable.

An audit at baseline `5628614a` then found that the canonical usage type states
no convention, so quota, settlement, the console telemetry, and the published
cache read share each derive a different one, and that the response path
removes a provider's content-coding claim from a body the pinned transport
cannot decode. M011 is implemented and closed through
`plans/closure/request-admission-wire/011-status.md` against ADR-0037, which
fixes the canonical convention, each consumer's
derivation, and the treatment of rows written before the change. The
content-coding finding moved to the coordinator-lifecycle roadmap, whose M001
owns the client-facing response contract; the request-side counterpart of
that rule is consumed by this subsystem's admission path and ingress filter.

A second audit at baseline `b407ea6c` then found four boundary cases of that
correction: a valid cached Anthropic streaming response fails its usage frame
as a malformed provider event, a provider that reports no cache counter
yields no client-facing total, the console publishes a second cache-read
share under a hit-rate label, and the operator re-pricing path prices a row
written under the earlier convention as though it carried the current one. The
two wire-kernel cases are M012. The console share belongs to the dashboard
roadmap's M015, the operator boundary to the operations-cli roadmap's M004,
and the milestone-identifier and closure-claim defects to the
planning-governance roadmap's M003. M011 is therefore no longer closed: its
closure record reads corrective pass required and its milestone row reads
closing.

## 12. Milestone status

| Milestone | Status | Implementation plan | Closure record | Blockers |
|---|---|---|---|---|
| 001 — inference body resource admission hardening | closed | `plans/implementation/request-admission-wire/001-inference-body-resource-admission-hardening.md` | `plans/closure/request-admission-wire/001-status.md` | none |
| 002 — wire-kernel extraction seam and contract freeze | closed | `plans/implementation/request-admission-wire/002-wire-kernel-extraction-seam-and-contract-freeze.md` | `plans/closure/request-admission-wire/002-status.md` | none |
| 003 — sans-I/O wire-kernel extraction and EggPool cutover | closed | `plans/implementation/request-admission-wire/003-sans-io-wire-kernel-extraction-and-eggpool-cutover.md` | `plans/closure/request-admission-wire/003-status.md` | none |
| 004 — fidelity, provenance, and conformance hardening | closed | `plans/implementation/request-admission-wire/004-fidelity-provenance-and-conformance-hardening.md` | `plans/closure/request-admission-wire/004-status.md` | none |
| 005 — planning reconciliation and minor wire cleanup | closed | `plans/implementation/request-admission-wire/005-planning-reconciliation-and-minor-wire-cleanup.md` | `plans/closure/request-admission-wire/005-status.md` | none |
| 006 — external semantic-producer consumer contract | closed | `plans/implementation/request-admission-wire/006-codegg-external-wire-consumer-contract.md` | `plans/closure/request-admission-wire/006-status.md` | none |
| 007 — terminal detail scrubbing and transport robustness corrections | closed | `plans/implementation/request-admission-wire/007-terminal-detail-scrubbing-and-transport-robustness.md` | `plans/closure/request-admission-wire/007-status.md` | none; closed through M009 |
| 008 — remote compaction capability contract | closed | `plans/implementation/request-admission-wire/008-remote-compaction-capability-contract.md` | `plans/closure/request-admission-wire/008-status.md` | none; ADR-0003 accepted |
| 009 — terminal detail redaction coverage correction | closed | `plans/implementation/request-admission-wire/009-terminal-detail-redaction-coverage-correction.md` | `plans/closure/request-admission-wire/009-status.md` | none |
| 010 — provider family identity and surface vocabulary disposition | closed | `plans/implementation/request-admission-wire/010-provider-family-identity-and-surface-vocabulary-disposition.md` | `plans/closure/request-admission-wire/010-status.md` | none; closed. The Gemini rejection work package was refuted at implementation time and the plan records the revised disposition. |
| 011 — canonical usage cache accounting | closing | `plans/implementation/request-admission-wire/011-canonical-usage-cache-accounting.md` | `plans/closure/request-admission-wire/011-status.md` | none; ADR-0037 accepted. Implemented at baseline `ef9e8975`; the audit at baseline `b407ea6c` found four boundary cases, so the milestone is not closed and the record reads corrective pass required. |
| 012 — canonical usage boundary cases | closed | `plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md` | `plans/closure/request-admission-wire/012-status.md` | none; ADR-0037 is accepted and decides both boundary cases. Implemented and closed at baseline `2eced181`. |
| 013 — principal-scoped raw-body admission | closed | `plans/implementation/request-admission-wire/013-principal-scoped-body-admission.md` | `plans/closure/request-admission-wire/013-status.md` | None; resource admission and capacity posture prerequisites are closed. |
| 014 — M013 closure citation correction | ready | `plans/implementation/request-admission-wire/014-m013-closure-citation-correction.md` | — | None; M013 is closed. Corrective from the 2026-12-13 review: the record's three citations resolve 49 and 14 lines before the code they name. |


## 13. Wire-kernel extraction extension

The M001 sections above remain the closed record for body admission. This
extension governs M002–M006 and does not reopen M001 implementation.

### Current extraction evidence

At baseline `61470ef788e287c49b4a51062eaba439049d46dc`, the reusable protocol machinery is concentrated in
`rust/src/wire/`, but the files are not yet a clean crate boundary:

- `wire/ir.rs` is mostly provider-neutral, but
  `ReasoningIntent::to_thinking_requirement` reaches into EggPool routing.
- `wire/adaptation.rs` owns the useful bounded loss vocabulary
  (`AdaptationNotice`, `LossPolicy`, exact/adapted/rejected behavior), but
  currently imports EggPool catalog capability types and
  `request::NativeRequestPreservation`.
- `wire/codecs.rs` and `wire/additional_codecs.rs` own OpenAI Chat,
  OpenAI Responses, Anthropic Messages, Gemini Interactions, and Gemini
  generateContent finite codecs, but client decoding calls back into
  `request::admission` and its EggPool-specific policy/limit helpers.
- `wire/registry.rs` mixes neutral codec/profile vocabulary with EggPool
  `Config` conversion.
- `wire/stream.rs` already has the desired sans-I/O incremental SSE decoder,
  terminal-evidence model, translated stream events, and native observation
  machinery with no transport ownership.
- `wire/runtime.rs` is intentionally *not* extraction material: it joins
  request admission, routing facts, selected profiles, body encoding,
  compaction, and EggPool coordinator/runtime policy.

The existing regression surface is substantial and must be treated as the
compatibility contract: `rust/tests/wire_adaptation.rs`,
`wire_codecs.rs`, `wire_multimodal.rs`, `wire_profiles.rs`,
`wire_qualification.rs`, `wire_runtime.rs`, `wire_stream.rs`,
`canonical_request.rs`, `codex_responses_compat.rs`,
`codex_compaction_compat.rs`, and the wire fixtures under
`tests/fixtures/wire/`.

### Target ownership after extraction

```text
EggPool request/server/coordinator/runtime policy
  - body/resource admission
  - stateless Responses product policy
  - token/context estimates
  - routing/catalog/config adapters
  - profile selection and compaction execution
  - provider transport and finalization
                |
                v
sans-I/O wire kernel
  - canonical request/response/event IR
  - presence and reasoning/tool/media semantics
  - bounded native provenance vocabulary
  - loss/adaptation policy and preflight fidelity
  - finite codecs
  - SSE framing/decoding/encoding and terminal evidence
  - neutral codec/profile identifiers
                |
                v
OpenAI Chat / OpenAI Responses / Anthropic Messages /
Gemini Interactions / Gemini generateContent
```

EggPool MUST remain the first and continuously qualified consumer. Extraction
must not introduce a second implementation, translated-payload chaining, an
HTTP/runtime dependency in the kernel, or an externally published artifact as
a prerequisite for EggPool builds.

### Milestone 002 — Wire-kernel extraction seam and contract freeze

Class: invariant

Objective: remove EggPool-only dependencies from the extractable protocol
modules and freeze current finite/streaming behavior before moving source
files. The milestone makes the boundary movable; it does not create a second
codec implementation or change public wire behavior.

Key exit conditions:

- protocol parsing is separated from EggPool's body/resource admission,
  stateless Responses policy, token estimates, routing conversion, and config
  conversion;
- neutral capability/provenance inputs replace imports from EggPool catalog
  and request types, with exact adapters at the EggPool boundary;
- all current numeric/media/depth semantics used by EggPool remain identical;
- a deterministic extraction contract corpus covers exact/adapted/rejected
  outcomes, same-surface preservation, usage, tools, multimodal blocks,
  reasoning, null-vs-missing presence, and stream terminal evidence;
- an enforceable dependency guard proves extractable modules do not import
  routing, catalog, config, request-runtime, provider, database, server, Tokio,
  Axum, Hyper, or transport state;
- all existing wire/Codex/request integration tests remain green.

### Milestone 003 — Sans-I/O wire-kernel extraction and EggPool cutover

Class: infrastructure

Objective: create one internal workspace crate containing the neutral wire
kernel and cut EggPool over to it without changing any client/provider behavior.

Hard dependency: M002 closed.

Key exit conditions:

- the workspace crate is `publish = false` during cutover and has no HTTP
  client/server, async runtime, credentials, retry, routing, SQLite, or config
  ownership;
- EggPool root modules become adapters/re-exports around the crate rather than
  carrying forked codec copies;
- `wire/runtime.rs`, request admission/resource budgeting, routing/catalog
  capability ownership, config projection, compaction execution, and provider
  transport remain in EggPool;
- OpenAI Chat, Responses, Messages, Gemini Interactions, and Gemini
  generateContent finite and streaming compatibility remain unchanged;
- native Responses request preservation and native stream
  observe-and-forward behavior remain native paths and are never forced
  through a lossy canonical re-encode;
- default and `--no-default-features` workspace qualification, dependency
  audit, and feature/dependency graph evidence close with no capability loss.

### Milestone 004 — Fidelity, provenance, and conformance hardening

Class: infrastructure

Objective: after the internal cutover is proven, turn the extracted kernel's
existing loss-aware behavior into a reusable, auditable API without changing
EggPool's externally observable decisions.

Hard dependency: M003 closed.

The public-kernel direction is deliberately narrower than another generic LLM
SDK. Current Rust alternatives already provide canonical provider models and
translation; the useful differentiation is explicit translation fidelity,
bounded source-native provenance, strict terminal evidence, and reusable
conformance vectors.

Key exit conditions:

- a pure preflight translation-plan API reports whether a conversion is exact,
  wire-normalized/semantically equivalent, lossy, or unsupported before
  encoding and uses the same decision engine as actual conversion;
- adaptation effects are typed and redaction-safe; existing EggPool notice
  codes and `LossPolicy::Warn/Reject` behavior either remain stable or have a
  proven compatibility mapping;
- source-native provenance is a separate bounded object from semantic IR, so
  same-surface restoration does not pollute the canonical model with arbitrary
  provider fields;
- provenance never fabricates provider-owned signatures, encrypted reasoning,
  IDs, or terminal events and has explicit completeness/truncation state;
- deterministic cross-surface and arbitrary-chunk-boundary stream conformance
  vectors live with the kernel and are also exercised by EggPool integration
  tests;
- no crates.io publication or repository split is required to close M004.
  External publication is a later release decision after the internal
  consumer has remained qualified.


### Milestone 005 — Planning reconciliation and minor wire cleanup

Class: polish

Objective: close the post-M004 cleanup debt without reopening the completed
wire-kernel architecture. Reconcile the request-admission-wire roadmap and
registry with the accepted M004 closure, eliminate the duplicated
client-executed `tool_search` declaration predicate behind one neutral
kernel helper, and make the currently unemitted `Approximated` effect class
an explicit documented reservation rather than an accidental-looking dead
variant.

Dependencies:

- M002, M003, and M004: hard, closed.
- No external dependency.

Deliverable boundary:

- planning/status reconciliation only; no rewrite of historical closure
  records or legacy plans;
- one neutral `eggpool-wire` classifier for client-executed
  `tool_search` declarations, reused by structural decode and EggPool native
  preservation;
- rustdoc/tests that make `AdaptationEffectClass::Approximated` intentionally
  reserved while current codecs continue to drop unsupported reasoning
  controls rather than claim approximation;
- no protocol, routing, admission, provider, config, storage, dependency, or
  publication change.

Exit conditions:

- the roadmap contains one row per M001–M005 milestone and no stale blocked
  M004 row;
- the registry identifies M004 as the latest completed extraction milestone,
  M005 as the ready/current corrective milestone while work is open, and
  transitions the subsystem to closed when M005 closure is accepted;
- the duplicated `is_client_tool_search_declaration` logic has one semantic
  owner in `eggpool-wire` and both decode/preservation paths prove identical
  acceptance for client/server/missing execution forms;
- `Approximated` is either explicitly documented/tested as reserved or,
  only if repository evidence proves it has no intended API role, removed
  with all exhaustive matches and docs updated; no existing fidelity outcome
  changes;
- `wire_extraction_contract`, `wire_kernel_boundary`, canonical request,
  Codex Responses, default, and no-default workspace suites remain green;
- closure record accepted with no medium-or-higher finding and no remaining
  contradictory request-admission-wire status metadata.


### Milestone 006 — External semantic-producer consumer contract

Status: closed.

Class: infrastructure

Objective: make the already-extracted `eggpool-wire` kernel directly consumable by a sibling application that starts from provider-neutral semantics, without forcing that caller to impersonate an EggPool client wire surface or construct EggPool runtime configuration.

Dependencies:

- M002–M005: hard, closed.
- No external runtime dependency. CodeGG is a downstream consumer and is not required to modify EggPool in order for implementation to begin.

Deliverable boundary:

- an explicit canonical request origin that can carry no source wire surface;
- a surface-oriented encode API over existing built-in codecs, with a closed option for OpenAI streaming-usage opt-in while default EggPool output remains unchanged;
- a bounded provider-neutral completed-tool-call accumulator over `CanonicalEvent`;
- package/source-isolated consumer tests and documentation that prove the crate remains sans-I/O and application-neutral;
- documentation reconciliation for the crate's actual publication/consumption status;
- `eggpool-wire 0.1.0` is already published on crates.io; this milestone does not publish a new version or change versioning policy;
- no provider transport, routing, account, config, persistence, or HTTP behavior change.

User/developer value: CodeGG and other semantic producers can share the exact protocol codecs and streaming state machines EggPool already qualifies instead of maintaining parallel OpenAI/Anthropic/Gemini serializers and SSE parsers.

Exit conditions:

- canonical-origin requests report no fabricated source surface in fidelity/errors;
- every existing wire-origin request preserves its current source identity and EggPool behavior;
- external callers can encode any current built-in surface without runtime path/priority objects;
- explicit OpenAI stream-usage opt-in is covered while default payloads remain unchanged;
- completed tool-call accumulation is bounded, interleaving-safe, terminal-aware, and exercised across all five current stream adapters and arbitrary chunk splits;
- `wire_kernel_boundary`, extraction/conformance, default/no-default, and strict workspace gates pass;
- closure records the immutable EggPool commit intended for the CodeGG dependency.
