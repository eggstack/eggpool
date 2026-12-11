# Public Deployment Milestone 057 — The member's own request log

Status: ready

Repository baseline: `c7a80697` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-57--the-members-own-request-log`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` (accepted; the public
  surface is a distinct surface with its own gates)
- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` (accepted;
  the public site's disclosure boundary is unchanged by this milestone)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (accepted; the member surface carries no client program)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (accepted; the public surface owns its pixel design system)
- None other is required: nothing is published to a visitor. The page shows
  a member their own rows, and the request row already carries the member's
  identity.

Primary class: capability

## 1. Objective

Let a member see the requests their own credentials made — when, which model,
which key, how long, what it cost, and how it ended — so that a developer
can debug a client without asking the operator.

The data is already there. Every request row carries the member's identity,
the credential's identity, the model, the status, the token counts, the
cost, the latency, and the time to first byte, and an index exists for
exactly this query. None of it reaches a member: the member's usage page
shows a per-model, per-window total and stops there. A member who sees a
failed call has no way to find the row, no way to tell which of their keys
made it, and no request identifier to quote, because the server does not
tell a client what identifier its call was recorded under.

This milestone adds the identifier to the response, and adds the member's
own rows to the member's own surface.

## 2. Why this milestone is ready

No decision is outstanding. ADR-0019 keeps the member surface distinct and
ADR-0032's disclosure boundary governs what the public site publishes; this
milestone publishes nothing to a visitor. ADR-0026 gives the member surface
a design system to render in. M005, M015, M017 and M054 are closed, so the
member surface, the credential list, and the console's own request
surfaces exist.

The request attribution columns and their index are already in the schema
and already written by the request path. The milestone adds no migration, no
stored state, no configuration leaf, and no public route.

## 3. Current implementation evidence

- The request insert writes the member's attribution on every request:
  `user_id`, `credential_id`, `auth_epoch`, `principal_kind`,
  `request_kind`, `parent_proxy_request_id`, and `client_country`
  (`rust/src/db/hot_statements.rs`, the request insert statement).
- The schema carries the columns a member's row needs: model id, status,
  status code, error class, started and completed timestamps, input and
  output tokens, cost in microdollars, upstream latency, time to first byte,
  streamed flag, protocol, retry count, and the cache token counts
  (`rust/assets/db/migrations/`, the `requests` table and its additive
  migrations).
- The schema also carries the columns a member's row must never show:
  `client_ip`, `provider_id`, `account_id`, `upstream_request_id`,
  `error_message`, `error_detail`, `thinking_trace_json`,
  `raw_usage_json`, `request_shape_hash`, and `stable_prefix_hash`.
- The purpose-built index exists:
  `idx_requests_user_recent ON requests(user_id, started_at DESC, id DESC)`
  (`rust/assets/db/migrations/0057_request_attribution.sql`).
- The member's usage page reads only the aggregate store and renders
  per-model, per-window totals (`rust/src/server/member_surface.rs`,
  `usage_body`).
- The member JSON usage endpoint returns budget rules, usage, allowance, and
  instance ceilings — aggregates, not requests
  (`rust/src/server/health.rs`, `user_budget_api`).
- The operator console has request-level surfaces of its own; they are
  operator-only and this milestone leaves them alone.
- The server assigns every inference request a proxy request identifier
  (`rust/src/server/inference.rs`, `new_proxy_request_id`), stores it on
  the row, and never returns it to the client. No response-side request
  identifier header exists anywhere in the server layer.
- The member's credential list already carries a label, a creation time, and
  a last-used time (`rust/src/server/member_surface.rs`,
  `account_body`), so a row can be attributed to a key the member already
  recognises.

## 4. Invariants that must not regress

- A member sees only their own requests. The filter is the session's user
  identity and is never taken from the request.
- No prompt, completion, raw body, request shape, stable prefix, thinking
  trace, raw usage, cache key, client address, upstream request identifier,
  provider identifier, upstream account name, or upstream secret reaches the
  page. The rendered column set is fixed and is stated in the code.
- A failure is shown as a typed class, never as raw provider text.
- The public site publishes nothing new. No request, no request identity, and
  no request count is published to a visitor.
- The operator console's request surfaces are unchanged, and the operator's
  view of a member's traffic is unchanged.
- The request path's writes are unchanged. This milestone adds a header to a
  response and a read of rows that already exist; it writes nothing new.
- The member surface stays server-rendered and script-free.
- The public surface's pixel design system stays code-owned. No colour, font,
  or raised element is added.
- Session, CSRF, transport, origin, and throttle rules are unchanged.

## 5. Scope

### In scope

- A response-side request identifier on every inference response, so that a
  client can quote the identifier its call was recorded under.
- A member route that renders the member's own requests, newest first, in
  bounded pages.
- The rendered row: the time, the model, the credential label, the principal
  kind, the status and status code, the error class when the request failed,
  the token counts, the cost, the upstream latency, the time to first byte,
  the streamed flag, the retry count, and the request identifier.
- The credential label join, so a member can tell which of their own keys
  made a call.
- A tooling guard that keeps the member request-log renderer free of the
  columns that must never be published.

### Explicitly out of scope

- The request body, the prompt, the completion, and every derived trace of
  them.
- The provider, the upstream account, the upstream request identifier, and
  the client address.
- The raw error text. A typed class is shown.
- The ingress country a request arrived from. The country derivation and its
  ingress trust rule were decided for an aggregate publication, and a
  per-row country needs the same trust question answered for a single
  request. It is a candidate for a later milestone, not this one.
- Internal selector requests. A member sees the logical requests their
  client made, not the gateway's own internal requests.
- An export, a machine-readable member request endpoint, a filter, a
  search, a date range, and a sort control.
- An administrator view of a member's requests, and any change to the
  operator console.
- A public request count, a public latency figure, or any change to the
  public statistics page.
- Retaining, indexing, or storing anything new.

## 6. Required production changes

**The response identifier.** Each inference surface already computes the
proxy request identifier before the request is admitted. The change is to
place that identifier on the response as a request-identifier header, with
the same bounded length the upstream identity headers already use. It is
not a secret: it names a row the member already owns. The header is added
to success and to failure responses alike, so a failed call is quotable as
readily as a successful one.

**The member query.** A bounded read over `requests` filtered by the
session's user identity, ordered by the existing index's own order —
`started_at` descending, then id descending — with a fixed page size and a
next-page link when a further page exists. The query selects an explicit,
named column list. It does not select the whole row and does not select any
column the page must not show, so a column added to the table later cannot
reach a member by accident.

**The credential join.** The member's own credential list supplies the
label. A row whose credential is no longer present shows no label rather
than an identifier the member could not act on.

**The status vocabulary.** A row states its status and, when it failed, its
status code and its error class. The error class is drawn from the
coordinator's own failure taxonomy and is bounded; the raw error text is
never read for the page.

**The page.** The member route renders in the member surface's shell, with
the member navigation gaining a destination. The page is bounded: a fixed
page size, a next link, and no filter, no search, and no date control. The
member's own aggregate usage page stays where it is and is not replaced.

**Authorization.** The route is behind the session gate and the existing
transport refusal. The user identity comes from the session, never from the
query string. An administrator keeps the console. A closed instance keeps
its console member surface unchanged.

## 7. Ordered work packages

### Work package A — The response request identifier

Intent: give the client something to quote.

Required changes: add the request-identifier header to the inference
responses at the point where the identifier is already computed; bound its
length; add it to failure responses as well as success responses.

Acceptance evidence: a finite response, a streaming response, an embedding
response, and a refused request each carry the identifier; the identifier on
the response equals the identifier on the stored row.

### Work package B — The member's own request rows

Intent: read the member's rows without reading anything else.

Required changes: add the bounded, user-scoped, ordered query with an
explicit column list; add a repository function that takes the user
identity and the page cursor and returns the named columns only.

Acceptance evidence: the query returns only the member's own rows; a second
member's rows never appear; the ordering matches the existing index's
order; the selected column list contains no client address, provider
identifier, account identifier, upstream request identifier, raw error
text, thinking trace, raw usage, or hash.

### Work package C — The rendered page

Intent: a member can read their own requests.

Required changes: add the member route; render the bounded page with the
named columns; join the credential label; add the member navigation
destination; state the page's bound plainly.

Acceptance evidence: the page renders for a member with requests; the
rendered markup contains no forbidden column; a failed request shows its
error class and no error text; a request made by one of the member's own
keys shows that key's label; a member with no requests sees the empty
state; an administrator keeps the console; a closed instance keeps its
console member surface.

### Work package D — The guard

Intent: keep the forbidden columns out.

Required changes: add a tooling guard that fails when the member
request-log query or renderer selects or renders a forbidden column.

Acceptance evidence: the guard fails against a renderer that selects the
client address or the provider identifier; the guard passes on the shipped
page.

### Work package E — Live capture and the verification matrix

Intent: prove the page and the header agree.

Required changes: none beyond the capture.

Acceptance evidence: on an isolated operator-public instance, a member makes
one successful and one failed request with a known credential, reads the
request identifier from the response header, and finds exactly those two
rows in the member's log with the expected model, status, and credential
label; the captured page is read at a desktop width and at a phone width.

## 8. Failure, cancellation, restart, contention semantics

The page is a read over rows that are written by the request path. A request
that is in flight may not yet have a completed row, so the log may lag the
client by the duration of the call; the page states that it shows completed
and failed requests, so a member is not misled by a missing row.

A cancelled client request may still leave a row, marked as interrupted.
That is the truthful record and the page shows it as it is.

The query takes no lock the request path needs. It reads committed rows
under the ordinary SQLite reader, so it neither blocks the request path nor
observes a half-written row. A restart loses nothing, because the rows were
already durable and the milestone writes nothing new.

The header addition is per response and stateless. A response that cannot
carry a header for any reason still succeeds; the header is never allowed to
fail a request.

## 9. Compatibility and migration

No migration. No stored state. No configuration leaf. The request path's
writes are unchanged.

The response gains one header. A client that ignores it is unaffected, and a
client that forwards it to an upstream sees a header the upstream already
understands, because the upstream identity headers use the same name.

The member surface gains one destination. The public site's routes, pages,
figures, vocabulary, and disclosure boundary are unchanged.

## 10. Required tests

- Unit test: the response carries the request identifier on a success
  response, on a streaming response, on an embedding response, and on a
  refused request; the identifier equals the one stored on the row.
- Unit test: the member query returns only the member's own rows, in the
  index's order, with a bounded page size.
- Integration tests in `rust/tests/public_member_surface.rs`: a member sees
  their own rows and no other member's; the rendered markup contains no
  forbidden column; a failed request shows an error class and no error
  text; the credential label is shown; a member with no requests sees the
  empty state; an administrator keeps the console; a closed instance keeps
  its console member surface.
- Integration test: a request identifier quoted from a response finds its
  row.
- Tooling test: the member request-log source selects no forbidden column.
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
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

The closure record must state which of these commands were actually run.

## 12. Documentation updates

- The member-facing documentation: the request log's existence, its bound,
  and the request identifier in the response.
- `rust/src/public_site_docs.rs`: the documentation topic that tells a
  member how to find a request, if the current text does not already.
- `plans/subsystems/public-deployment-roadmap.md`: this milestone's status
  row when it closes.
- `plans/registry.md`: this milestone's status.
- `CHANGELOG.md`: an entry naming the member request log and the response
  request identifier.
- `AGENTS.md`: a convention line, if the milestone introduces a rule a
  later change would break — for example that the member request log names
  no provider and no raw error text.

## 13. Acceptance criteria

- Every inference response carries the request identifier under which the
  call was recorded, on success and on failure alike.
- A member of an operator-public instance reaches a page that lists their
  own requests, newest first, in bounded pages.
- The page shows the time, the model, the credential label, the principal
  kind, the status and status code, the error class of a failure, the token
  counts, the cost, the upstream latency, the time to first byte, the
  streamed flag, the retry count, and the request identifier.
- The page shows no prompt, no completion, no body, no client address, no
  provider, no upstream account, no upstream request identifier, and no raw
  error text.
- A member never sees another member's request.
- The public site publishes nothing new.
- The operator console's request surfaces are unchanged.
- The member surface stays server-rendered and script-free.

## 14. Stop conditions

Stop and report rather than improvise when: the member query cannot be
served without a forbidden column; the request identifier cannot be placed
on the response without changing the request path's writes; the row's
metadata is insufficient to identify a request without the client address
or the upstream identifier; the page would need a client program; the scope
grows into an export, a filter, a machine-readable member endpoint, an
administrator view, or a public figure.

## 15. Closure evidence required

The closure record must contain: the exact baseline and the exact
implementation commit; the response header captured live on a success
response, a streaming response, and a refused request; the identifier on the
response matched to the identifier on the stored row; the member's log page
captured live from an isolated operator-public instance and read before the
record is written; the captured markup searched for each forbidden column,
with none present; proof that a second member's rows never appear; the
member navigation's new destination shown on the captured page; the list of
verification commands that were actually run with their results; the
tooling guard's failure against a forbidden column; and an explicit
statement of what was not verified.

## 16. Handoff notes

The parent session does the work. Subagents are unreliable on this codebase.

Rust tests are serial. Never run the tooling suite beside a cargo build.

The `requests` table is wide and grows. The member query must name its
columns explicitly and must never select the row and filter in Rust; the
index `idx_requests_user_recent` exists for this exact access pattern, and
a query that cannot use it will turn a member's page into a table scan.

The credential list the member already sees is the label source. Do not
store a second copy of a label on the request row.

A request identifier on a response is a new fact in the member's hands. It
names a row the member already owns, and it must not carry anything else:
no path, no timestamp beyond what the row already holds, and no upstream
value.
