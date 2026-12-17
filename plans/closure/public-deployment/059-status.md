# Public Deployment Milestone 059 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/059-the-response-request-identifier-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-59--the-response-request-identifier-corrected`

Repository baseline reviewed: `6dfad915` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `6a4c49e1` — the implementation commit for M059: it carried the one owner
  that writes both response-identifier names, the ingress block that keeps a
  client-supplied copy of either name off the provider hop, the unit and
  integration tests, the tooling guard, this closure record, the roadmap
  rows, the registry rows, the corrected M057 plan, and the documentation.
  The change set was created from `6dfad915` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked capture
  tree and `mock.pid` are development artefacts and are not part of the
  change set.

## 1. Executive finding

Milestone 059 is closed. The server wrote `x-eggpool-request-id` on every
post-admission inference response, and the member's own request log showed
the same identifier. The server had in fact been writing a response-side
request identifier since long before that milestone existed: the coordinator
added `x-proxy-request-id` to the responses it built, carrying the same
value. A client therefore received two names for one identifier, one of them
undocumented, and the pair it saw depended on whether the call had
succeeded — a refusal after admission was built from an empty header map and
carried one name.

The milestone makes the relationship explicit and structural. One function
owns the response identifier and writes both names from one bounded value,
so the two cannot drift apart, and `insert` replaces any earlier copy of a
name, so the coordinator's own copy of the alias is replaced by the same
value rather than appended beside it. Every post-admission response now
carries the same pair, on a success, on a streamed response, on an embedding
response, and on a refusal after admission alike.

The published documentation names both headers, says which one the member's
own log shows, and says that the two carry the same value. The M057 plan's
three false or imprecise sentences are corrected, because that plan is the
document the next implementer reads.

One scope interpretation is recorded explicitly here. The plan's scope
section listed the ingress block list beyond the name it already carried as
out of scope, while its acceptance criteria and its invariants required that
a client-supplied copy of *either* name reach neither a provider nor the
reported value. The alias is now blocked at ingress alongside the
member-facing name, which satisfies the acceptance criteria literally and
follows the existing precedent of blocking EggPool-owned names. No header is
withdrawn, the request path's writes are unchanged, and nothing is published
to a visitor.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Every post-admission response carries the member-facing name | rust/src/server/inference.rs:470 | pass | The finite, streamed, compaction, and embedding responses all insert it, and the typed refusal after admission inserts it too. |
| Every post-admission response carries the pre-existing alias | rust/src/server/inference.rs:475 | pass | The live success, the live streamed success, and the live refusal after admission each carried both names. |
| The two names carry equal values | rust/src/server/inference.rs:484 | pass | Both names are written from one bounded value; the live responses carried the same identifier under each name. |
| A refusal produced before the handler carries neither name | rust/src/server/inference.rs:512 | pass | The live instance answered an unauthenticated request `401` with neither name present. |
| The identifier remains bounded to 128 characters in both names | rust/src/server/inference.rs:476 | pass | The bound is applied once, before either name is written, so it holds for both. |
| A client-supplied copy of either name never reaches a provider | rust/src/server/inference.rs:542 | pass | The alias joined the blocked list; the upstream received neither name across the captured posts. |
| A client-supplied copy of either name never changes the reported value | rust/src/server/inference.rs:484 | pass | A request carrying both names was answered with the instance's own identifier. |
| The identifier on the response is the identifier the member's own log shows | rust/tests/public_member_surface.rs:1122 | pass | The live member log showed the identifier the live success carried, and that log is the projection of the stored row, so the response, the row, and the page agree on one identifier. |
| The coordinator's own alias write cannot drift from the server's | rust/src/coordinator/finite.rs:2503 | pass | The server's `insert` replaces the coordinator's copy of the name with the same value, so exactly one value per name is on the response. |
| The published documentation names both headers and their relationship | docs/api-reference.md:21 | pass | The response-header note names both, says they carry the same identifier, and says a client-supplied copy of either is not forwarded upstream. |
| The M057 plan no longer claims that no response-side request identifier header exists | plans/implementation/public-deployment/057-the-members-own-request-log.md:109 | pass | The two false sentences are corrected; the rest of the plan is unchanged. |
| The request path's writes are unchanged | rust/src/coordinator/attempt.rs:664 | pass | The identifier was already computed and stored; this milestone only places it on the response, under two names. |
| The member's request log is unchanged | rust/src/server/member_surface.rs:1835 | pass | The log's read, its columns, its bound, its ordering, its pagination, and its guard are untouched. |

## 3. Production implementation evidence

- The two names and the bound:
  `rust/src/server/inference.rs:470` names `x-eggpool-request-id`,
  `rust/src/server/inference.rs:475` names `x-proxy-request-id` and
  documents it as the compatibility alias the coordinator has always
  written, and `rust/src/server/inference.rs:476` bounds the value at 128
  characters.
- The one owner: `rust/src/server/inference.rs:484`
  (`insert_proxy_request_id_header`) truncates the identifier to the bound
  and then writes both names from that one value. `HeaderMap::insert`
  replaces any earlier copy of a name, so the coordinator's own copy of the
  alias cannot survive beside the server's.
- Every post-admission surface: the finite response
  (`rust/src/server/inference.rs:294`), the streamed response and the
  streamed error envelope (`rust/src/server/inference.rs:335`), the
  compaction response (`rust/src/server/inference.rs:168`), the embedding
  response, which shares the finite builder
  (`rust/src/server/inference.rs:82`), and the typed refusal after
  admission (`rust/src/server/inference.rs:503`, which reaches
  `rust/src/server/inference.rs:512`).
- The ingress boundary: `rust/src/server/inference.rs:541`
  (`filtered_incoming_headers`) holds the blocked list, which now carries
  fourteen names, and `rust/src/server/inference.rs:552` shows the alias
  beside the member-facing name in it. A client-supplied copy of either name
  is therefore dropped before the provider hop.
- The coordinator's own writes are unchanged:
  `rust/src/coordinator/finite.rs:2503` still adds the alias to a finite
  response, `rust/src/coordinator/streaming/coordinator.rs:1674` and
  `rust/src/coordinator/streaming/coordinator.rs:1692` still add it to the
  streamed response and the streamed error headers, and
  `rust/src/coordinator/endpoints.rs:2093` still adds it to the exported
  header builder.
- The outbound hop is unchanged:
  `rust/src/coordinator/attempt.rs:640` copies the client's own
  `x-request-id` toward the provider, and
  `rust/src/coordinator/attempt.rs:664` replaces that name with the
  instance's own request identifier.
- The tests: `rust/src/server/inference.rs:625` and the assertions around
  it cover the finite success, the streamed response, the refusal after
  admission, the refusal before the handler, the bound under both names, the
  ingress block, and the exact spelling of both names;
  `rust/tests/public_member_surface.rs:1122` covers the live pairing of the
  response's identifier with the member's own log; and
  `rust/tests/on_prem_attribution.rs:375`,
  `rust/tests/on_prem_attribution.rs:384`, and
  `rust/tests/on_prem_attribution.rs:398` extend the attribution target's
  success assertion to require the alias, an equal value, and exactly one
  alias header.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_attribution -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

Formatting clean; strict Clippy clean on the default and the no-default
feature sets; the no-default check clean; the serial Rust suite passed 1890
tests with 0 failed and 2 ignored across 122 suites; the focused targets
passed — `public_member_surface` 18, `operations_o005` 16, and
`on_prem_attribution` 3, with 0 failed each. The tooling suite passed 517
tests with 1 skipped; the release-docs validation reported `status: pass` over
7 documents; Pyright reported 0 errors and 0 warnings over `scripts/`; and
the whitespace check was clean.

Two commands reported failures, and both are pre-existing at the baseline
commit and are not caused by this change set. `uv run ruff format --check
scripts/ tests/tooling/` reported that four files would be reformatted, and
`uv run ruff check scripts/ tests/tooling/` reported four `E501` errors.
The four files are `tests/tooling/test_browser_origin_provenance.py`,
`tests/tooling/test_member_client_configuration.py`,
`tests/tooling/test_member_request_log.py`, and
`tests/tooling/test_member_support_surface.py`. Each was copied out of the
baseline commit and linted with the same ruff, and the same four files, the
same four errors, and the same formatting hunks were reported before this
change set and after it; the change set added no new violation. The
repository's `ruff` pin is a floating range and the installed ruff is
newer than the one the committed files were formatted against. The new guard
file this milestone adds is clean under both commands.

### The two names, live

Against an isolated operator-public instance on loopback, with a member's own
credential, and a loopback upstream that logged the headers it received:

```text
POST /v1/chat/completions  200 OK
x-eggpool-request-id: proxy-18f03c6ffecf8448-1
x-proxy-request-id:   proxy-18f03c6ffecf8448-1

POST /v1/chat/completions  200 OK   (stream: true)
content-type: text/event-stream
x-eggpool-request-id: proxy-18f03c701398f558-2
x-proxy-request-id:   proxy-18f03c701398f558-2

POST /v1/chat/completions  503 Service Unavailable
x-eggpool-request-id: proxy-18f03c7013e924b0-3
x-proxy-request-id:   proxy-18f03c7013e924b0-3

POST /v1/chat/completions  401 Unauthorized
(neither name)
```

The first is a success, the second a streamed success whose names arrived
before its first body byte, the third a refusal after admission, and the
last a refusal produced before the handler, which carries neither name
because the identifier does not exist yet at that point. The alias appeared
exactly once on the success: the coordinator's copy is replaced, not
appended.

The identifier on the response is the identifier the member's own log shows.
The response `proxy-18f03c6ffecf8448-1` is the row the member's request
log shows, and the same page carried none of the forbidden columns.

Both names are response-only. A request that carried a client-supplied copy
of *both* names was answered with the instance's own identifier
`proxy-18f03c7014114620-4`, the client's own `x-request-id` was not
echoed back in the response, and the upstream received neither name across
the three captured posts and never the client-supplied identifier.

### The guards, proven non-vacuous

The guards were not merely green. Two deliberate perturbations were made and
reverted, and the restoration of each file was asserted:

```text
CAUGHT  the published note drops the alias name
    FAILED tests/tooling/test_response_request_identifier.py::test_api_reference_documents_both_response_identifier_names
CAUGHT  the M057 plan denies the response-side header again
    FAILED tests/tooling/test_response_request_identifier.py::test_m057_plan_acknowledges_the_existing_response_identifier
2 of 2 perturbations were caught
```

The first perturbation removed the alias name from the published
response-header note, and the guard failed with `the response-header note must
name X-Proxy-Request-Id`. The second restored the M057 plan's denial of the
response-side header, and the guard failed with `M057 must not deny that a
response-side request identifier header existed`. Both perturbations were
reverted, and each reverted file was confirmed byte for byte identical to its
state before the perturbation.

### What was not verified

The embedding response and the compaction response were not each captured
live; both share the builders the unit tests exercise, and the finite
response was captured live.

The streamed error envelope — the `execution.error_body` branch of
`finish_stream_execution` (`rust/src/server/inference.rs:335`, with the
insertion at `rust/src/server/inference.rs:347`) — was not captured live and
has no test of its own; it shares the insertion helper the streamed-success
test exercises, and the live streamed capture was a success.

The refusal produced before the handler was captured live as an
unauthenticated `401`; a transport refusal and a throttle refusal before
admission were not each captured.

The outbound hop's own replacement of the client's `x-request-id` was not
re-measured live beyond the client's identifier not being echoed back and
neither response name reaching the upstream; the coordinator's replacement of
that name is unchanged code.

## 5. Invariant review

- The response identifier is bounded and response-only. The bound is
  `rust/src/server/inference.rs:476` and it is applied once, before either
  name is written.
- A client-supplied copy of either name reaches neither a provider nor the
  reported value. The blocked list at `rust/src/server/inference.rs:542`
  carries both names, and the live upstream received neither.
- The client's own `x-request-id` keeps its own name on the request side
  and is not echoed back under either response name.
- The two names carry the same value on every post-admission response
  alike. The live success, the live streamed success, and the live refusal
  after admission each carried one identifier under both names.
- The member's request log is member-scoped, bounded, ordered, and free of
  the columns the plan forbids. Nothing in this milestone changed it.
- The request path's writes are unchanged. The identifier was already
  computed and stored; this milestone only places it on the response.
- The public site publishes nothing new. No public route, published figure,
  or vocabulary changed.
- The operator console's request surfaces are unchanged.

## 6. Failure and recovery review

- Duplicate delivery: not applicable. A header is written once per response,
  from one value, and `insert` leaves one value per name.
- Cancellation races: not applicable. The identifier is computed before the
  request is submitted and is carried on whatever response the request
  produces, including a cancelled one.
- Restart: not applicable. The identifier is derived, not stored, and the
  request path's writes are unchanged.
- Partial persistence failure: not applicable. Nothing new is persisted.
- Stale state: not applicable. There is no state behind the header.
- Contention and resource release: not applicable. The insertion is a
  bounded string operation on a header map.
- Malformed input: the only caller-controlled input near the identifier is
  the client's own headers, and the ingress block drops a client-supplied
  copy of either name before the provider hop. The alias is a response name
  and is never read from the request.
- Unauthorised input: the identifier names a row the member already owns. It
  carries no path, no timestamp, no upstream value, and no credential.

## 7. Migration and compatibility review

No migration, no stored state, and no configuration leaf. The schema chain
is unchanged and the request path's writes are byte for byte the same.

A success response is unchanged: it already carried both names with the same
value, and it still does. A refusal after admission gains the alias beside
the member-facing name; a client that reads either name reads the same
identifier it read before, and a client that reads only the member-facing
name is unaffected. A refusal before the handler is unchanged and carries
neither name.

The identifier's bound is unchanged and now demonstrably applies to every
name that carries it.

Withdrawing the alias later is a compatibility change and is not part of
this milestone; it would need an accepted decision record, and that record's
threshold is the one `plans/adrs/README.md` sets for a public compatibility
contract.

The one change a client can observe at the ingress boundary is that a
client-supplied `x-proxy-request-id` is now dropped before the provider
hop, where it was previously forwarded. That is the scope interpretation
recorded in section 1, it follows the same rule the member-facing name
already followed, and it is the behaviour the plan's acceptance criteria
require.

## 8. Security review

- Authentication: unchanged. The inference paths sit behind the existing
  session and credential gates.
- Secret handling: the identifier is not a secret. It names a row the
  member already owns, and it carries no path, no upstream value, and no
  credential.
- Disclosure: the two names carry nothing a visitor could read, and the
  member's log remains the only surface that shows the identifier.
- Privilege bounds: unchanged. The identifier names a row the member
  already owns.
- Denial of service: the insertion is a bounded string operation on a
  header map, and the bound holds for both names.
- Injection: a header value that cannot be a header value is dropped rather
  than failing the request, so a malformed identifier cannot break the
  response.
- Audit: the milestone adds no write, so it adds no audit row.

## 9. Documentation and operations

- `docs/api-reference.md:17` and `docs/api-reference.md:21` state the
  response header, the alias, their shared identifier, the bound, and that a
  client-supplied copy of either name neither reaches a provider nor
  replaces the instance's own identifier.
- `docs/api-reference.md:499` and `docs/api-reference.md:500` name the
  member-facing header in the member's request-log section and point at the
  alias.
- `AGENTS.md:292` records the convention that the alias carries the same
  bounded value from one place and is not a defect.
- `CHANGELOG.md` records the two names and the corrected plan wording.
- `plans/implementation/public-deployment/057-the-members-own-request-log.md`:
  three sentences are corrected and nothing else in that plan changed.
- Guards: `tests/tooling/test_response_request_identifier.py` pins the
  published documentation and the corrected M057 plan, and
  `tests/tooling/test_closure_record_citations.py` now covers milestones 35
  through 59, so this record's own citations and vocabulary are checked by it.

### The M057 plan's three corrected sentences, as they now read

1. "The server assigns every inference request a proxy request identifier
   (`rust/src/server/inference.rs`, `new_proxy_request_id`) and stores it
   on the row."
2. "The response already carried that identifier under the coordinator's own
   pre-existing name, `x-proxy-request-id` (`rust/src/coordinator/finite.rs`,
   `client_response`; `rust/src/coordinator/streaming/coordinator.rs`,
   `client_headers`), so a response-side request identifier header did exist
   in the server layer before this milestone; this milestone names the
   member-facing header `x-eggpool-request-id` beside it."
3. "The client's own `x-request-id` is forwarded toward the provider on the
   ingress hop and is replaced by the instance's own request identifier on
   the outbound hop (`rust/src/coordinator/attempt.rs`,
   `add_forwarded_headers`; `add_request_identity_headers`), and it is not
   echoed back under either name."

The two false sentences the first pair replaced were "stores it on the row,
and never returns it to the client" and "No response-side request identifier
header exists anywhere in the server layer"; the third replaced "keeps being
forwarded to the provider unchanged".

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The coordinator still writes the alias on the responses it builds, so the value is written twice and the server's write replaces the coordinator's copy | No drift is possible, because the server's `insert` replaces the name, but the coordinator's write is now redundant | A milestone that owns the response header set end to end may remove the coordinator's copy; the one owner stays the server's function until then |
| low | The alias is blocked at the ingress, which the plan's scope section had listed as out of scope | A client-supplied `x-proxy-request-id` is now dropped before the provider hop, where it was previously forwarded | The scope interpretation is recorded in section 1 and in the plan; a client that relied on its own value reaching a provider would notice, and such a client has no reason to exist |

| low | The repository's tooling files do not satisfy the installed ruff's format and line-length rules, and the four files that do not are unchanged by this milestone | The two lint commands report four files and four errors, and the same report appears at the baseline commit | A separate change may reformat those four files against the installed ruff; this milestone's own tooling file is clean |
No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 059 is closed, and the next dependency may proceed. The
milestone's exit conditions are met: the response identifier has one owner,
every post-admission response carries the same pair with equal values, the
bound holds for both names, a client-supplied copy of either name reaches
neither a provider nor the reported value, and the published documentation
and the corrected plan state what the code does. No header was withdrawn, no
public route, published figure, stored value, migration, or configuration
leaf was introduced, and the request path's writes are unchanged. The
deferred work the roadmap records — an export, a machine-readable member
request endpoint, a filter, a date range, an administrator view of a
member's requests, and a per-request ingress country — stays deferred.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M059 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/public-deployment/059-status.md`, and names the milestone in
the closed-milestone summary and in the public-deployment subsystem row;
`plans/subsystems/public-deployment-roadmap.md` moves row 59 from `ready` to
`closed` with the closure-record path; and
`plans/implementation/public-deployment/059-the-response-request-identifier-corrective.md`
moves its status from `ready` to `implemented`.
