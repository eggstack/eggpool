# Public Deployment Milestone 057 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/057-the-members-own-request-log.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-57--the-members-own-request-log`

Repository baseline reviewed: `23e5638f` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `2e9a1a6f` — the implementation commit for M057: it carried the response
  request identifier, the extended member-scoped read, the member route and
  its page, the tooling guard, and the documentation. The change set was
  created from `23e5638f` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked capture
  tree and `mock.pid` are development artefacts and are not part of the
  change set.

## 1. Executive finding

Milestone 057 is closed. Every request the instance records already carried
a member's identity, a credential identity, a model, a status, token
counts, a cost, and a latency, and an index existed for exactly the query a
member would want. None of it reached the member, and the server had one
piece of the answer to give: the identifier the row was written under, which
it computed, stored, and never returned. A member whose client failed had a
per-model total, no row, no key to quote, and no way to tell which of their
own credentials made the call.

Two things now exist. Every post-admission inference response carries
`x-eggpool-request-id`, the identifier under which that call was recorded,
on a success and on a refusal after admission alike. And the member's own
surface lists that member's logical requests, newest first, in bounded pages,
with the credential label joined, so a member can read the same row the
instance wrote.

The read was extended in place rather than duplicated: the one existing
user-scoped request read grew the page's column set, kept its bound, kept
its ordering, and kept the `request_kind = 'logical'` predicate that keeps
the gateway's own selector children off a user-facing surface. The query
names its columns explicitly, so a column added to the table later cannot
reach a member by accident, and the columns the page must never show — the
client address, the provider, the upstream account, the upstream request
identifier, the raw error text, the thinking trace, the raw usage, and the
request hashes — are named in a tooling guard that fails when either the
query or the renderer reaches for one.

The identifier is response-only and its name is the instance's own. A
client-supplied `x-eggpool-request-id` is dropped before the provider hop
and never replaces the instance's value; the client's own `x-request-id`
keeps its own name on the request side. Nothing is published to a visitor,
the operator console's request surfaces are untouched, and the request
path's writes are unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Every post-admission inference response carries the request identifier | rust/src/server/inference.rs:470 | pass | The header name is `x-eggpool-request-id`; the finite, streaming, and embedding responses insert it, and the error arm inserts it too. |
| The identifier is bounded | rust/src/server/inference.rs:471 | pass | The value is truncated to 128 characters before it is placed on the response. |
| A refusal after admission is quotable as readily as a success | rust/src/server/inference.rs:491 | pass | The live instance answered `429` and `503` with the header present and the row recorded. |
| A refusal before the handler carries no header | rust/src/server/middleware.rs:160 | pass | The live instance answered an unauthenticated request `401` with no request-identifier header; the refusal is produced before the handler, where the identifier does not exist yet. |
| The identifier on the response is the identifier on the stored row | rust/tests/on_prem_attribution.rs:419 | pass | The live response `proxy-18f030253b492728-5` is the row the member's own log shows, with the same model, status, and token counts. |
| The client's own `x-request-id` is not replaced by the new header | rust/src/server/inference.rs:629 | pass | A request that carried `x-request-id: client-trace-id-42` was answered with the instance's own identifier, and no `x-request-id` appeared in the response; the ingress hop keeps the client's own header. |
| A client-supplied `x-eggpool-request-id` never reaches a provider | rust/src/server/inference.rs:539 | pass | The upstream received no header of that name; the name is in the blocked ingress list. |
| A member reaches a page listing their own requests | rust/src/server/member_surface.rs:1835 | pass | The live page rendered seven rows, every one of them the signed-in member's own. |
| The page shows the columns the plan names and nothing else | rust/src/server/member_surface.rs:1726 | pass | The live table carried fifteen headers, and a search of the whole document for each forbidden column found none. |
| The read is bounded, ordered, and member-scoped | rust/src/identity.rs:144 | pass | The read clamps its limit, orders by `started_at DESC, id DESC`, filters the session's user identity, and keeps `request_kind = 'logical'`. |
| A member never sees another principal's row | rust/tests/public_member_surface.rs:1066 | pass | The integration test seeds a second principal's row and asserts the member's page does not carry it. |
| A failure is shown as a typed class, never as raw provider text | rust/src/server/member_surface.rs:1741 | pass | The live page showed `error`, `503`, and `NoEligibleRoute`, and no provider text. |
| The page names the credential the call was made with | rust/src/identity.rs:155 | pass | Every live row carries the label `review client`, joined from the member's own credential list. |
| The member navigation carries the new destination | rust/src/server/member_surface.rs:52 | pass | The live page's member navigation carries `Requests` pointing at `/my-account/requests`. |
| The public site publishes nothing new | rust/src/server/mod.rs:1571 | pass | The route is a member route under `/my-account`; no public path, published figure, or vocabulary changed. |
| The operator console's request surfaces are unchanged | rust/src/server/member_surface.rs:1849 | pass | The extended read has one caller, the member page; the console reads its own surfaces. |
| The request path's writes are unchanged | rust/src/db/hot_statements.rs:22 | pass | The identifier was already computed and stored; the milestone only places it on the response. |

## 3. Production implementation evidence

- The header name and its bound:
  `rust/src/server/inference.rs:470` names `x-eggpool-request-id` and
  `rust/src/server/inference.rs:471` bounds the value at 128 characters.
  `rust/src/server/inference.rs:473` places it on a header map, dropping a
  value that cannot be a header rather than failing the request.
- The finite response:
  `rust/src/server/inference.rs:306` places the identifier on the finite
  response, and the embedding response is the same builder;
  `rust/src/server/inference.rs:347` places it on a stream that fails
  before its body begins, and `rust/src/server/inference.rs:375` places
  it on the streamed response before the body stream starts.
- The error arm: `rust/src/server/inference.rs:491` is the error response
  that carries the identifier, and `rust/src/server/inference.rs:289` is
  the handler's typed-error arm that uses it.
- The ingress boundary: `rust/src/server/inference.rs:539` puts the name in
  the blocked list, so a client-supplied copy never reaches a provider.
- The member-scoped read: `rust/src/identity.rs:144` is the one
  user-scoped request read; it takes the session's user identity, a bound, a
  keyset cursor, and names its columns explicitly.
  `rust/src/identity.rs:121` is the projection it fills, and it carries no
  provider identifier, no client address, no upstream request identifier, and
  no raw error text.
- The member page: `rust/src/server/member_surface.rs:1711` is the page
  size, `rust/src/server/member_surface.rs:1718` is the page's query
  shape, `rust/src/server/member_surface.rs:1726` is the renderer,
  `rust/src/server/member_surface.rs:1807` is the next-page link, and
  `rust/src/server/member_surface.rs:1835` is the route's handler.
- Routing and navigation: `rust/src/server/mod.rs:1571` mounts the route,
  and `rust/src/server/member_surface.rs:52` carries the member navigation
  with its new destination.
- The table's own scope: `rust/src/public_site.rs:287` adds the
  member-scoped `.site-request-log` rule so a value in the table reads as
  one word and the table scrolls on a phone; the shared table rule is
  untouched.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

### Results

Formatting clean; strict Clippy clean on the default and the no-default
feature sets; the no-default check clean; the serial Rust suite passed 1876
tests with 0 failed and 2 ignored across 122 suites; the tooling suite
passed 513 tests with 1 skipped; the release-docs validation reported
`status: pass` over 7 documents. No command timed out and none was skipped.

### The header, live

Against an isolated operator-public instance on loopback, with a member's own
credential:

```text
POST /v1/chat/completions  200 OK
x-eggpool-request-id: proxy-18f030253b492728-5

POST /v1/chat/completions  200 OK   (stream: true)
content-type: text/event-stream
x-eggpool-request-id: proxy-18f030253ca73088-6

POST /v1/chat/completions  429 Too Many Requests
x-eggpool-request-id: proxy-18f03021af18fba0-1

POST /v1/chat/completions  503 Service Unavailable
x-eggpool-request-id: proxy-18f03021c4b56480-3

POST /v1/chat/completions  401 Unauthorized
(no x-eggpool-request-id)
```

The first is a success, the second a streamed success whose header arrived
before its first body byte, the third a refusal after admission because the
request carried no output cap for the member's spend ceiling, the fourth a
refusal after admission because no account was eligible for the requested
model, and the last a refusal before the handler, which carries no header
because the identifier does not exist yet.

The identifier on the response is the identifier on the row. The response
`proxy-18f030253b492728-5` is the row the member's own log shows: model
`acme-large`, status `completed`, code `200`, 12 input tokens, 8 output
tokens. The refused call `proxy-18f02c959ab76f50-4` is on the same page as
`error`, `503`, and `NoEligibleRoute`.

The header is response-only. A request that carried
`x-eggpool-request-id: client-supplied-fake-id` was answered with the
instance's own identifier, and the upstream received no header of that name
at all. The upstream did receive an `x-request-id`, and it was the
instance's own proxy request identifier: the ingress hop forwards the
client's `x-request-id` (`rust/src/coordinator/attempt.rs:640`, pinned by
`rust/src/coordinator/attempt.rs:857`) and the outbound hop then replaces
it with the instance's own value
(`rust/src/coordinator/attempt.rs:664`). That replacement is the shipped
behaviour and this milestone did not change it; what the milestone guarantees
is that a client's identifier is never echoed back in the response under
either name.

### The member's page, live

Read from the signed-in member's own session on the same instance, before
this record was written. The page is titled `Request log`, states that it
shows at most 50 of the member's own requests, and carries fifteen columns:
the started time, the model, the credential, the principal kind, the status,
the code, the error class, the input tokens, the output tokens, the cost, the
upstream latency, the time to first byte, the streamed flag, the retries, and
the request identifier.

The seven rows the live page carried were all the signed-in member's own,
newest first, every one of them labelled with the member's own credential
`review client`. A search of the whole rendered document for each of
`client_ip`, `provider_id`, `account_id`, `upstream_request_id`,
`error_message`, `error_detail`, `thinking_trace_json`,
`raw_usage_json`, `request_shape_hash`, and `stable_prefix_hash` found none of them.

The member navigation on that page carries eight destinations —
`Overview`, `Account`, `My models`, `Clients`,
`Requests`, `Usage`, `Support`, and `Password` — and the new one,
`Requests`, points at `/my-account/requests`.
and neither capture reported body overflow, duplicate element ids, or
console errors.

### The guard, proven non-vacuous

The guard was not merely green. Two deliberate perturbations were made and
reverted:

```text
baseline                                   4 passed
query selects r.client_ip                  1 failed, 3 passed
renderer names provider_id                 1 failed, 3 passed
restored                                   4 passed
```

The first perturbation added a forbidden column to the member query and the
guard failed with `the member request query must not select client_ip`. The
second named a forbidden column in the member page's renderer and the guard
failed with `the member request page must not render provider_id`. Both
perturbations were reverted, and the working tree was confirmed clean
afterwards.

Not verified: the page's second page was never rendered live, because the
live member had seven rows and the page size is fifty, so the next-page link
was exercised only by the code and not by a click; the live instance carried
one member, so the cross-principal isolation was proved by the integration
test rather than by a second live member; and a response refused after
admission by a budget, a model the member may not call, and a malformed body
were not each exercised — the two refusals that were captured are the ones
above.

## 5. Invariant review

- A member sees only their own requests. The filter is the session's user
  identity and is never taken from the request, and the read keeps the
  `request_kind = 'logical'` predicate
  (`rust/src/identity.rs:144`), so the gateway's own selector requests
  never appear.
- The response identifier is named `x-eggpool-request-id`, is bounded, and
  is response-only. A client-supplied copy of that name is blocked at the
  ingress (`rust/src/server/inference.rs:539`), and the client's own
  `x-request-id` is not echoed back under either name.
- The rendered column set is fixed and is stated in the code. No prompt, no
  completion, no body, no client address, no provider, no upstream account,
  no upstream request identifier, and no raw error text reaches the page; the
  tooling guard fails when either the query or the renderer reaches for one.
- A failure is shown as a typed class. The live page showed
  `NoEligibleRoute`, never provider text.
- The public site publishes nothing new. The route is a member route, the
  request identity is not published, and the public statistics page and its
  figures are untouched.
- The operator console's request surfaces are unchanged. The extended read
  has exactly one caller, the member page.
- The request path's writes are unchanged. The milestone adds a header to a
  response and reads rows that already exist.
- The member surface stays server-rendered and script-free.
- The public surface's pixel design system stays code-owned. The page uses
  the existing shell, the existing palette, and one member-scoped table rule
  (`rust/src/public_site.rs:287`); no colour, font, or raised element was
  added.
- Session, CSRF, transport, origin, and throttle rules are unchanged. The
  route sits behind the existing session gate.

## 6. Failure and recovery review

- Duplicate delivery: not applicable. The page renders rows and writes
  nothing, so there is nothing to duplicate.
- Cancellation races: not applicable to the read. The request path may
  still be writing a row when the page reads, and the reader observes
  committed rows only, so it never sees a half-written row.
- Restart: not applicable. The rows were already durable, and the milestone
  writes nothing new, so a restart loses nothing.
- Partial persistence failure: not applicable. Nothing is persisted.
- Stale state: the log may lag the client by the duration of a call. The
  page states that a request that is still running is not there yet and that
  a cancelled request is shown as it was recorded, so the lag is explained
  rather than hidden.
- Contention and resource release: the read takes no lock the request path
  needs and holds the runtime lease only for the duration of the read.
- Malformed input: the only caller-controlled input is the page cursor, and
  it is a bounded keyset pair, never a free-text query.
- Unauthorised input: the user identity comes from the session, never from
  the query string, and the credential join is constrained to the
  credential's own user, so a member cannot widen the read.

## 7. Migration and compatibility review

No migration, no stored state, and no configuration leaf were added. The
schema chain is unchanged by this milestone, and the request path's writes
are byte-for-byte the same.

The response gains one header. A client that ignores it is unaffected, and
a client that reads it gains the identifier its call was recorded under. The
ingress header set the coordinator forwards is unchanged apart from the one
blocked name, so a client-supplied `x-eggpool-request-id` neither reaches a
provider nor changes the value the instance reports, and the client's own
`x-request-id` keeps its own name on the request side.

The member surface gains one destination and one route. The public site's
routes, pages, figures, vocabulary, and disclosure boundary are unchanged,
and the member's own aggregate usage page stays where it is.

One compatibility limit is worth stating plainly: the identifier names a
row, so it is useful to a member whose own credential made the call and to
the operator, and it is not a bearer token for anything. It is bounded at 128
characters and it carries nothing but the row's own identity.

## 8. Security review

- Authentication: the route sits behind the existing session gate, the
  existing transport refusal, and the existing origin rules.
- Secret handling: the identifier is not a secret; it names a row the member
  already owns. It carries no path, no upstream value, and no credential.
- Disclosure: the page's column set is an allowlist, and the columns the
  plan forbids are named in the tooling guard
  (`tests/tooling/test_member_request_log.py:116` and
  `tests/tooling/test_member_request_log.py:146`). The live document was
  searched for each of them and carried none.
- Privilege bounds: the read is scoped to the session's user identity, and
  the credential join is scoped to the same identity, so no member can read
  another's row and no orphaned credential label leaks across principals.
- Denial of service: the page reads a bounded number of rows over the index
  the request path already maintains, performs no outbound probe, and has no
  filter, search, or date range that could widen the scan.
- Injection: every rendered value goes through the existing escaping helper,
  and the error class is a bounded typed token from the coordinator's own
  taxonomy rather than free text.
- Audit: the milestone adds no write, so it adds no audit row and changes
  no audit actor.

## 9. Documentation and operations

- `docs/api-reference.md:17` states the response header, its bound, and
  that a client-supplied copy neither is forwarded upstream nor replaces the
  instance's own identifier.
- `docs/api-reference.md:486` lists the member's request-log page beside
  the other member routes and states that it shows the same identifier the
  inference response returned.
- `CHANGELOG.md` records the member's own request log and the response
  request identifier.
- `AGENTS.md` records the convention that every post-admission inference
  response carries the identifier and that the member's own log reads the
  same identifier.
- `architecture/overview.md` records the new member route.
- Guards: `tests/tooling/test_member_request_log.py` pins the column
  allowlist, the logical-request predicate, the table's own scope, and the
  renderer's column set; it was perturbation-tested rather than merely
  observed green.

The member-facing documentation topic vocabulary is unchanged. The six
code-owned topics already tell a member where to find their requests, and a
seventh topic was not added.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The plan's §3 sentence that the coordinator "forwards a client-supplied `x-request-id` to the provider unchanged" describes the ingress hop only; the outbound hop replaces that header with the instance's own request identifier, as measured live | The invariant that matters — a client's identifier is never echoed back in the response, and the new name is response-only — holds and was measured; the sentence is imprecise about the outbound hop | A future milestone that changes the provider-facing request identity may correct the plan's wording; no code change is required here |
| low | The cross-principal isolation was proved by the integration test rather than by a second live member on the instance | The live instance carried one member, so the live page could only be checked for its own rows | A second member on a live instance would close this |
| low | The page's second page was never rendered live | The next-page link was exercised by the code and by the integration path, not by a live click, because the member had seven rows and the page size is fifty | A member with more than fifty requests would close this |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 057 is closed, and the next dependency may proceed. The
milestone's exit conditions are met, the header is bounded and
response-only, the read is bounded and member-scoped, and no public route,
published figure, stored value, migration, or configuration leaf was
introduced. The deferred work the roadmap records — an export, a
machine-readable member request endpoint, a filter, a date range, an
administrator view of a member's requests, and a per-request ingress country
— stays deferred.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M057 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/public-deployment/057-status.md`, and names the milestone in
the closed-milestone summary and in the public-deployment subsystem row;
`plans/subsystems/public-deployment-roadmap.md` moves row 57 from `ready`
to `closed` with the closure-record path; and
`plans/implementation/public-deployment/057-the-members-own-request-log.md`
moves its status from `ready` to `implemented`.
