# Public Deployment Milestone 059 — The response request identifier corrected

Status: implemented

Repository baseline: `6dfad915` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-59--the-response-request-identifier-corrected`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (accepted; the public surface is a distinct surface with its own gates)
- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` (accepted;
  the public site's disclosure boundary is unchanged by this milestone)
- None other is required: the response identifier already exists and is
  already bounded. This milestone makes the names that carry it explicit and
  equal, and corrects the plan that misdescribed it. It adds no capability and
  removes nothing a client can read.

Primary class: invariant

## 1. Objective

Close the defect an audit of milestone 057 found in the response request
identifier.

The server now writes `x-eggpool-request-id` on every post-admission
inference response, and the member's own request log shows the same
identifier. The server has in fact written a response-side request identifier
since before that milestone existed: the coordinator adds `x-proxy-request-id`
to the responses it builds, carrying the same value. A client therefore
receives two names for one identifier, one of them undocumented, and the
milestone that introduced the second name was written on a premise that was
false.

The premise is stated twice in the M057 plan: that the server "never returns
it to the client" and that "No response-side request identifier header exists
anywhere in the server layer". Both sentences are untrue of the code the
milestone shipped against, and the milestone's verification never looked for
a second name, because it verified that its own header was present rather
than that the response carried one identifier.

The milestone makes the relationship explicit and structural. One function
owns the response identifier and writes both names from one bounded value, so
the two cannot drift apart, and a refusal after admission carries the same
pair a success carries. The documentation states which name is the
member-facing one, which is the compatibility alias, and that they carry the
same value. The M057 plan's false sentences are corrected, because that plan
is the document the next implementer reads.

## 2. Why this milestone is ready

No decision is outstanding and no hard dependency is open. ADR-0019 keeps the
member surface distinct, ADR-0032's disclosure boundary governs the public
site, and this milestone publishes nothing to a visitor.

Milestone 057 is closed through `plans/closure/public-deployment/057-status.md`,
and its plan `plans/implementation/public-deployment/057-the-members-own-request-log.md`
is the plan this milestone corrects. The response identifier, its bound, its
ingress block, and the member's own request log all exist and work.

This is a corrective pass over closed scope. It reopens nothing M057
delivered: the member's log, the read it uses, the guard over the forbidden
columns, and the request path's writes are untouched.

## 3. Current implementation evidence

- The server writes the response identifier from one place, bounded to 128
  characters, under the name `x-eggpool-request-id`
  (`rust/src/server/inference.rs`, `insert_proxy_request_id_header`;
  `PROXY_REQUEST_ID_HEADER`; `MAX_PROXY_REQUEST_ID_CHARS`).
- Every post-admission surface calls it: the finite response
  (`rust/src/server/inference.rs`, `finish_finite_execution`), the streamed
  response and the streamed error envelope
  (`rust/src/server/inference.rs`, `finish_stream_execution`), the
  compaction response (`rust/src/server/inference.rs`,
  `handle_finite_compact`), the embedding response, which shares the finite
  builder (`rust/src/server/inference.rs`, `embeddings`), and the typed
  refusal the endpoint answers after admission
  (`rust/src/server/inference.rs`, `error_body_response_with_proxy_request_id`;
  `error_body_response_inner`).
- The coordinator has written a response-side request identifier of its own
  for much longer: `x-proxy-request-id` is added to the finite response it
  builds (`rust/src/coordinator/finite.rs`,
  `FiniteCoordinator::client_response`), to the streamed response and the
  streamed error headers (`rust/src/coordinator/streaming/coordinator.rs`,
  `StreamingCoordinator::client_headers`; `StreamingCoordinator::error_headers`),
  and to the exported header builder the endpoint adapter offers
  (`rust/src/coordinator/endpoints.rs`, `build_stream_response_headers`),
  which no current caller invokes.
  That header predates milestone 057 by the whole of the coordinator work:
  the legacy dispatch plan that introduced it is
  `plans/072-upstream-dispatch-retry-and-response-isolation.md`.
- Both names carry the same value. The server generates the identifier once
  per request (`rust/src/server/inference.rs`, the inference handlers, which
  call `rust/src/coordinator/endpoints.rs`, `new_proxy_request_id`) and hands
  the same string to the coordinator, so
  the coordinator's header and the server's header are the same identifier
  written twice.
- The two names are not equally present. A success copies the coordinator's
  headers and adds the server's, so it carries both. A refusal after
  admission is built from an empty header map
  (`rust/src/server/inference.rs`, `error_body_response_inner`), so it
  carries only `x-eggpool-request-id`. The pair a client sees therefore
  depends on whether the call succeeded.
- The ingress block already keeps the name off the provider hop
  (`rust/src/server/inference.rs`, `filtered_incoming_headers`), and the
  client's own `x-request-id` is not echoed back under either name.
- The outbound hop replaces the client's `x-request-id` with the instance's
  own request identifier: the forwarded header set carries the client's value
  (`rust/src/coordinator/attempt.rs`, `add_forwarded_headers`) and the
  instance's own identity then overwrites that name
  (`rust/src/coordinator/attempt.rs`, `add_request_identity_headers`).
- The published documentation names only one of the two
  (`docs/api-reference.md`, the response-header note near the top of the
  file), and the member's own log section names only `X-EggPool-Request-Id`.
- The operator instruction file records the same single name
  (`AGENTS.md`, the response-identifier convention).
- The M057 closure record measured the header's presence on a success, a
  streamed success, a refusal after admission, and a refusal before the
  handler. It did not measure whether the response carried any other
  identifier, and its live captures quoted only the one name.

### The unclosed finding this milestone closes

| Severity | Finding | Where it is | Required action |
|---|---|---|---|
| medium | The response carries two names for one identifier — the server's `x-eggpool-request-id` and the coordinator's pre-existing `x-proxy-request-id` — with the same value on a success, the alias absent on a refusal after admission, and neither the M057 plan nor the published documentation stating the relationship | `rust/src/server/inference.rs`, `insert_proxy_request_id_header`, against `rust/src/coordinator/finite.rs`, `FiniteCoordinator::client_response`; `rust/src/coordinator/streaming/coordinator.rs`, `StreamingCoordinator::client_headers` and `StreamingCoordinator::error_headers`; `rust/src/coordinator/endpoints.rs`, `build_stream_response_headers` | One owner writes both names from one bounded value, on every post-admission response alike; the documentation states the relationship; the M057 plan's false sentences are corrected |

### The M057 closure's own findings

The M057 closure record left three low findings open, and this milestone
closes one of them and leaves the other two where they are.

The low finding that the plan's wording about the outbound `x-request-id`
hop was imprecise is closed by this milestone's correction of that wording:
the sentence is now exact about the ingress hop and the outbound hop, and
the plan says so where the implementer reads it.

The second low finding — the cross-principal isolation was proved by the
integration test rather than by a second live member — and the third, that
the page's second page was never rendered live, were closed by the audit's
live evidence: a second member's rows were absent from a live page, and a
member with more rows than the page size rendered a second page whose
tampered cursors stayed member-scoped. They are recorded here because the
M057 closure record cannot be rewritten, not because they need work.

### Why the closed milestone's verification missed it

The M057 closure verified that its own header was present, bounded, and
equal to the identifier on the stored row. Every one of those checks is
satisfied by a response that carries a second name as well, so none of them
could see the duplication.

The premise that made the milestone sound necessary was never tested. The
plan read the code that computed the identifier and saw that the value was
stored on the row, and it read the response builder, which did not add the
identifier — and from those two facts it concluded that no response-side
request identifier header existed anywhere in the server layer. The
coordinator's own header was in a different module, under a different name,
in the layer the plan's evidence section did not cite. The plan cited the
server's inference module and the coordinator's attempt module; the header
lived in the coordinator's finite, streaming, and endpoint modules.

The live capture made the omission easy to miss. Each capture quoted one
header from a response that carried two, because the capture was reading the
header the milestone was about.

The guard the milestone shipped — the tooling guard over the member
request-log's forbidden columns — cannot see a response header, and the
milestone's own unit tests asserted the presence of one name and never
asserted that the response carried one identifier. Nothing in the milestone's
evidence asked whether a second name existed.

## 4. Invariants that must not regress

- Every post-admission inference response carries the request identifier, on
  a success, on a streamed response, on an embedding response, and on a
  refusal after admission alike.
- The identifier is bounded to 128 characters, and the bound applies to every
  name that carries it.
- The names that carry the identifier carry the same value. A client that
  reads either one reads the identifier the call was recorded under.
- The response identifier is response-only. A client-supplied
  `x-eggpool-request-id` never reaches a provider and never changes the
  value reported, and the client's own `x-request-id` is not echoed back
  under either name.
- A member sees only their own requests. The request log's read, its
  `request_kind = 'logical'` predicate, and its explicit column list are
  unchanged.
- No prompt, completion, raw body, client address, provider identifier,
  upstream account name, upstream request identifier, raw error text,
  thinking trace, raw usage, cache key, or secret reaches a member-facing
  surface.
- The public site publishes nothing new. No request, no request identity, and
  no request count is published to a visitor.
- The operator console's request surfaces are unchanged, and the request
  path's writes are unchanged.
- The member surface stays server-rendered and script-free.
- Session, CSRF, transport, origin, and throttle rules are unchanged.

## 5. Scope

### In scope

- One owner for the response identifier: the server's insertion function
  writes both the member-facing name and the pre-existing alias from one
  bounded value.
- The alias present on a refusal after admission, so that every
  post-admission response carries the same pair.
- The published documentation states both names, which is the member-facing
  one, which is the alias, and that they carry the same value.
- The correction of the M057 plan's two false sentences and its one imprecise
  sentence.
- The operator instruction file's convention line, the tests that pin the
  equality of the two names, and the guard that keeps the relationship
  documented.

### Explicitly out of scope

- Removing the alias. `x-proxy-request-id` predates milestone 057 and a
  client may already read it; withdrawing a published response header is a
  compatibility change and needs an accepted decision record of its own.
- The outbound `x-request-id` hop. The coordinator replaces the client's
  value with the instance's own before the provider hop, and that behaviour
  is unchanged.
- The member's request log: its read, its column set, its pagination, its
  empty state, its credential label, its navigation, and its guard.
- The identifier's format, its generation, its storage on the request row,
  and its bound.
- The upstream request identifier the coordinator reads back from a provider.
- The ingress block list beyond the two names it now carries. The alias is a
  response name, so a client-supplied copy of it is dropped at the ingress
  beside the member-facing name; nothing else on the list changed.
- A machine-readable member request endpoint, an export, a filter, a
  date range, and an administrator view of a member's requests.
- A new route, a public page, a stored value, a migration, and a
  configuration leaf.

## 6. Required production changes

**One owner for the response identifier.** The server's insertion function
(`rust/src/server/inference.rs`, `insert_proxy_request_id_header`) is the
place that decides which names carry the identifier and what they carry. It
writes the member-facing name `x-eggpool-request-id` and the pre-existing
alias `x-proxy-request-id` from the one bounded value, so the two cannot
diverge. Both names are written on every path that calls the function: the
finite response, the streamed response, the streamed error envelope, the
compaction response, the embedding response, and the typed refusal after
admission.

The alias's presence on the success paths is unchanged: those responses
already carry it, because the coordinator adds it to the headers the server
copies, and the server's value is the same identifier written from the same
string. The server's write replaces the coordinator's copy with the same
value, so nothing a client reads changes on those paths. The one visible
change is on the refusal after admission, which now carries the alias beside
the member-facing name, as every other post-admission response does.

The coordinator's own insertions are left where they are
(`rust/src/coordinator/finite.rs`, `FiniteCoordinator::client_response`;
`rust/src/coordinator/streaming/coordinator.rs`,
`StreamingCoordinator::client_headers`, `StreamingCoordinator::error_headers`;
`rust/src/coordinator/endpoints.rs`, `build_stream_response_headers`).
They are the coordinator's own contract for the surfaces it builds, and the
server layer is where the client's response is assembled.

**The ingress.** The alias is a response name, so the ingress block now
carries it beside the member-facing name. A client-supplied copy of either
name is dropped before the provider hop, which is the property the
acceptance criteria state. The list grew by one name and changed nothing
else.

**The documentation.** `docs/api-reference.md` states that the response
carries `X-EggPool-Request-Id`, that the instance also carries the
pre-existing `X-Proxy-Request-Id` on the same responses with the same value,
that the first is the name the member's request log shows, and that a
client-supplied copy of either name neither reaches a provider nor replaces
the instance's own identifier.

**The M057 plan's wording.** The M057 plan is an operational document that
may be corrected, and three of its sentences are not true of the code it
describes. Two sentences in its evidence section claim that the server never
returns the identifier to the client and that no response-side request
identifier header exists anywhere in the server layer; both are false, and
the second names the very fact this milestone makes structural. One sentence
in its invariants section says the client's own `x-request-id` keeps being
forwarded to the provider unchanged; that is true of the ingress hop and
false of the outbound hop, which replaces that name with the instance's own
request identifier. The three sentences are corrected in place to say what
the code does. No other part of the M057 plan is touched, and its closure
record is not touched at all.

## 7. Ordered work packages

### Work package A — One owner, two names, one value

Intent: make the response carry one identifier under two names that cannot
disagree.

Required changes: in `rust/src/server/inference.rs`, give the alias its own
name beside the member-facing one and write both from the one bounded value
inside the insertion function. Every path that calls the function therefore
carries the same pair, including the refusal after admission. Drop a
client-supplied copy of the alias at the ingress beside the member-facing
name, so neither name reaches a provider.

Acceptance evidence: a finite success, a streamed success, a streamed error
envelope, an embedding response, and a refusal after admission each carry
both names, and the two values are equal in every case; a value longer than
the bound is truncated in both names; and the refusal before the handler
still carries neither.

### Work package B — The documentation

Intent: state the relationship where a client reads it.

Required changes: update the response-header note in `docs/api-reference.md`
to name both headers, to say which is the member-facing one, to say that they
carry the same value, and to keep the statement that a client-supplied copy
of either name neither reaches a provider nor replaces the instance's own
identifier. Update the member request-log section's reference to the header
name so that it names the member-facing one and points at the alias.

Acceptance evidence: the published note names both headers and states that
their values are equal; the member section names the member-facing header
and points at the alias; the published documentation's own link check passes.

### Work package C — The M057 plan's correction

Intent: stop the next implementer from reading a false premise.

Required changes: correct the two false sentences in the M057 plan's evidence
section and the one imprecise sentence in its invariants section, so that the
plan says the response already carried an identifier under the coordinator's
name and says exactly what happens to the client's own `x-request-id` at
each hop.

Acceptance evidence: the corrected plan names the coordinator's header as the
pre-existing response-side identifier; the corrected plan says the ingress
hop forwards the client's `x-request-id` and the outbound hop replaces it
with the instance's own; and no other part of the plan differs from what was
written.

### Work package D — The tests and the guard

Intent: keep the two names equal and the relationship documented.

Required changes: add unit tests in `rust/src/server/inference.rs` that
assert both names are present and equal on a success, on a streamed response,
and on a refusal after admission, and that the bound applies to both. Add a
tooling guard that fails when the published documentation names only one of
the two headers, and a guard that fails when the M057 plan claims that no
response-side request identifier header exists.

Acceptance evidence: each guard fails against a deliberate perturbation and
passes on the shipped text; both perturbations are reverted and the tree is
confirmed clean.

### Work package E — The live capture

Intent: show the pair on a real instance, on a success and on a refusal.

Required changes: none beyond the capture.

Acceptance evidence: on an isolated operator-public instance, a success
response, a streamed response, and a refusal after admission each carry both
names with equal values, and a refusal before the handler carries neither;
the identifier on the response is the identifier on the stored row and the
identifier the member's own log shows.

## 8. Failure, cancellation, restart, contention semantics

The milestone changes which names a response carries, not what the response
contains.

Duplicate delivery: not applicable. A header is written once per response,
from one value.

Cancellation races: not applicable. The identifier is computed before the
request is submitted and is carried on whatever response the request
produces, including a cancelled one.

Restart: not applicable. The identifier is derived, not stored, and the
request path's writes are unchanged.

Partial persistence failure: not applicable. Nothing new is persisted.

Stale state: not applicable. There is no state behind the header.

Contention and resource release: not applicable. The insertion is a bounded
string operation on a header map.

Malformed input: the only caller-controlled input near the identifier is the
client's own headers, and the ingress block already drops a client-supplied
copy of the member-facing name before the provider hop. The alias is a
response name and is never read from the request.

Unauthorised input: the identifier names a row the member already owns. It
carries no path, no timestamp, no upstream value, and no credential.

## 9. Compatibility and migration

No migration, no stored state, and no configuration leaf. The schema chain is
unchanged and the request path's writes are byte for byte the same.

A success response is unchanged: it already carried both names with the same
value, and it still does. A refusal after admission gains the alias beside
the member-facing name; a client that reads either name reads the same
identifier it read before, and a client that reads only the member-facing
name is unaffected. A refusal before the handler is unchanged and carries
neither name.

The identifier's bound is unchanged and now demonstrably applies to every
name that carries it.

Withdrawing the alias later is a compatibility change and is not part of this
milestone; it would need an accepted decision record, and that record's
threshold is the one `plans/adrs/README.md` sets for a public compatibility
contract.

The member's request log is unchanged in every respect: its read, its
columns, its bound, its ordering, its pagination, its empty state, and its
guard.

## 10. Required tests

- Unit test in `rust/src/server/inference.rs`: a finite success carries
  both names and their values are equal; a streamed response carries both
  names and their values are equal; the streamed error envelope carries both
  names; a refusal after admission carries both names; a refusal before the
  handler carries neither.
- Unit test in `rust/src/server/inference.rs`: the value is truncated to
  the bound in both names.
- Unit test in `rust/src/server/inference.rs`: the member-facing name is
  still `x-eggpool-request-id`, and a client-supplied copy of that name
  still does not reach a provider and does not change the reported value.
- Integration test in `rust/tests/public_member_surface.rs`: the
  identifier on the response is the identifier the member's own log shows.
- Tooling test: the published documentation names both headers and states
  that their values are equal.
- Tooling test: the M057 plan no longer claims that no response-side request
  identifier header exists in the server layer.
- Rust tests run serially with `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

Plus the focused targets:

```bash
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_attribution -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

The closure record must state which of these commands were actually run.

## 12. Documentation updates

- `docs/api-reference.md`: the response-header note names both headers,
  states that they carry the same value, states which one the member's own
  request log shows, and keeps the statement that a client-supplied copy of
  either name neither reaches a provider nor replaces the instance's own
  identifier.
- `docs/api-reference.md`: the member request-log section names the
  member-facing header and points at the alias.
- `plans/implementation/public-deployment/057-the-members-own-request-log.md`:
  the two false sentences in its evidence section and the one imprecise
  sentence in its invariants section, corrected to match the code.
- `AGENTS.md`: the response-identifier convention line states that the
  pre-existing alias carries the same value, so a later change does not treat
  the second name as a defect.
- `plans/subsystems/public-deployment-roadmap.md`: this milestone's status
  row when it closes.
- `plans/registry.md`: this milestone's status.
- `CHANGELOG.md`: an entry naming the response identifier's two names and
  the corrected plan wording.

## 13. Acceptance criteria

- Every post-admission inference response carries both the member-facing
  `x-eggpool-request-id` and the pre-existing `x-proxy-request-id`, with
  equal values, on a success, on a streamed response, on an embedding
  response, and on a refusal after admission alike.
- A refusal produced before the handler carries neither name.
- The identifier remains bounded to 128 characters in every name that carries
  it.
- A client-supplied copy of either name neither reaches a provider nor
  changes the value reported.
- The published documentation names both headers, states which one the
  member's request log shows, and states that the two carry the same value.
- The M057 plan's evidence section no longer claims that the server never
  returns the identifier or that no response-side request identifier header
  exists in the server layer, and its invariants section says exactly what
  happens to the client's own `x-request-id` at each hop.
- The member's request log, the request path's writes, the public site's
  published figures, and the operator console are unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: the two names cannot be kept
equal without changing the value a client already reads; the coordinator's
own header turns out to be relied on by a surface the server layer does not
own; making the alias present on a refusal after admission would change a
client's parsing of an error response; the M057 plan's wording cannot be
corrected without changing its objective, its scope, or its acceptance
criteria; the scope grows into withdrawing a header, a new protocol, a
machine-readable member endpoint, an export, or a change to the request
path's writes.

## 15. Closure evidence required

The closure record must contain, with every code citation written as a
`path:line` that resolves inside the repository: the exact baseline and the
exact implementation commit; a live capture of a success response, a streamed
response, and a refusal after admission, each showing both names and their
equal values, and a refusal before the handler showing neither; the
identifier on the response matched to the identifier on the stored row and to
the identifier the member's own log shows; the list of verification commands
that were actually run with their results; each tooling guard's failure
against its deliberate perturbation, both reverted; the M057 plan's three
corrected sentences quoted as they now read, with the rest of the plan
unchanged; and an explicit statement of what was not verified.

## 16. Handoff notes

The parent session does the work. Subagents are unreliable on this codebase.

Rust tests are serial. Never run the tooling suite beside a cargo build.

The response header set is assembled in two layers, and the defect lived in
the seam between them: the coordinator builds the headers of a response it
executes, and the server layer assembles the response the client receives.
A change to the response's headers has to be read across both layers, and
the evidence section of a plan has to cite both.

The M057 closure record is not rewritten by this milestone, and neither is
the M057 plan's objective, its scope, or its acceptance criteria. Only three
sentences of the plan are corrected, and each correction is a statement about
what the code does.

The member's own request log is a closed milestone's deliverable and is not
reopened. The guard over its forbidden columns is unchanged and still runs.

A refusal produced before the handler has no identifier, because the
identifier does not exist yet at that point. That is unchanged, and a test
asserts it, because a response that carries an identifier on a refusal it
never admitted would name a row that was never written.

The identifier is not a secret. It names a row the member already owns, and
it must not grow anything else: no path, no timestamp beyond what the row
holds, and no upstream value.
