# Public Deployment Milestone 058 — The member's client configuration corrected

Status: implemented

Repository baseline: `6dfad915` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-58--the-members-client-configuration-corrected`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (accepted; the member surface is a distinct surface with its own gates)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (accepted; the member surface carries no client program)
- None other is required: the member's configuration is already rendered and
  already published. This milestone corrects a derivation and an encoding in
  that rendering. It adds no capability, no route, no stored value, and no
  decision.

Primary class: polish

## 1. Objective

Close the two defects an audit of milestone 055 found in the member's own
client configuration.

The first is a derivation that disagrees with itself. Four production sites
derive a base-URL root the same way — the API root is the base URL without its
`/v1` suffix — and the member's context derives it a fifth way, by trimming
trailing slashes off the raw declared origin. On an instance whose declared
public origin carries a path prefix, the two answers differ and the member's
is the wrong one: it names the API root where the operator's names the root
above it.

The second is an unencoded query value. The member's model chooser builds
`?model=…` from a model identifier with only HTML escaping applied, so an
identifier carrying `&`, `+`, `#`, or `%` produces a link whose parameter the
server reads back as something other than the model that was chosen. The
module already holds a percent-encoder, and the request log's own next-page
link uses it.

Neither defect is visible in the shipped rendering today. The root is carried
in a field no renderer reads, and no model identifier in the shipped catalogue
carries a character that breaks the link. Both are latent: the first becomes
a defect the moment a renderer reads the root, and the second the moment a
member's model list gains an identifier with a reserved character in it.

This milestone makes the root one derivation, makes the chooser's query value
encoded, and pins both with tests and a guard.

## 2. Why this milestone is ready

No decision is outstanding and no hard dependency is open. ADR-0019 keeps the
member surface a distinct surface with its own gates, and ADR-0028 keeps it
free of a client program, so the pages this milestone touches already have
the design language and the renderer's rules they will keep.

Milestone 055 is closed through
`plans/closure/public-deployment/055-status.md`, and its plan
`plans/implementation/public-deployment/055-the-members-own-client-configuration.md`
is the plan this milestone corrects. The member's own model projection, the
declared public origin, the two member routes, and the eleven renderers all
exist and work; the milestone renders what is already implemented and changes
nothing a member sees.

This is a corrective pass over closed scope. It reopens nothing M055
delivered and it does not reach into the operator's command-line behaviour,
the public site, or the request path.

## 3. Current implementation evidence

- The member's narrow context is built from the instance's declared public
  origin and carries four fields — the base URL, the base-URL root, the
  credential, and the member's model list
  (`rust/src/operations/integrations.rs`, `SnippetContext`).
- The member's context derives its root by trimming trailing slashes off the
  raw origin: `base_url_root: origin.trim_end_matches('/')`
  (`rust/src/operations/integrations.rs`, `member_snippet_context`). The same
  function normalises the member's base URL through the configuration's own
  normaliser (`rust/src/config.rs`, `normalize_advertise_base_url`), which
  strips a trailing slash and preserves a `…/v1` path, including a reverse
  proxy prefix such as `/prefix/v1`.
- Four other production sites derive a root the same way — the base URL
  without its `/v1` suffix (`rust/src/operations/integrations.rs`,
  `build_context`; `build_endpoint_context_with_credential`;
  `build_remote_context_from_config`; `apply_overrides`). The operator's
  local contexts pair `http://{host}:{port}/v1` with `http://{host}:{port}`,
  and the remote context strips the `/v1` suffix from the advertised base URL.
- The two wider contexts carry the same field
  (`rust/src/operations/integrations.rs`, `IntegrationContext`;
  `RemoteIntegrationContext`), and the operator's context is converted into
  the narrow one field for field
  (`rust/src/operations/integrations.rs`, `IntegrationContext::snippet_context`).
- No renderer reads the field. The eleven renderers read the context's base
  URL and never its root (`rust/src/operations/integrations.rs`,
  `render_target`, and the eleven builders beside it). Across the whole
  repository the field is written in five production places and read in none;
  its only readers are a `Debug` formatter and the tests that assert it.
- The member's model chooser writes the chosen model into the target page's
  query string with HTML escaping alone
  (`rust/src/server/member_surface.rs`, `client_target_body`): the link is
  built as `?model={model}` and the value is escaped for HTML, not encoded
  for a query string.
- The same module already holds a percent-encoder and already uses it for a
  query value (`rust/src/server/member_surface.rs`, `urlencode`;
  `request_log_next_link`). The encoder's output is `unreserved` characters,
  `+`, and `%XX`, none of which need HTML escaping.
- The server's own decoder matches that encoder. The query extractor reads
  through the standard form-urlencoded reader, which splits a query on `&`
  and `=`, reads `+` as a space, and percent-decodes the rest, so a value
  the module encodes decodes back to the identifier it came from. The
  request log's own next-page link already carries a timestamp through that
  pair, so both halves of the round trip are in the codebase and in use.
- The member's target page reads the query back and filters the requested
  model against the member's own authorized list before it renders
  (`rust/src/server/member_surface.rs`, `client_target_page`; the query
  extractor is `ClientTargetQuery`).
- The member's rendered configuration is otherwise correct: the live capture
  in the M055 closure record shows all eleven targets naming the declared
  origin and the environment variable `EGGPOOL_API_KEY`, with no resolved
  secret and no LAN address.

### The unclosed findings this milestone closes

| Severity | Finding | Where it is | Required action |
|---|---|---|---|
| low | The member's base-URL root is derived by a different rule from the operator's, and on a prefix-bearing origin the two disagree: the member's value names the API root where the operator's names the root above it | `rust/src/operations/integrations.rs`, `member_snippet_context` against `build_context`, `build_endpoint_context_with_credential`, `build_remote_context_from_config`, and `apply_overrides` | One derivation, used by every site that carries a root, with a test per site |
| low | The member's model chooser builds a query value with HTML escaping alone, so an identifier carrying a reserved character is read back as a different model | `rust/src/server/member_surface.rs`, `client_target_body` | Encode the query value with the encoder the module already holds, and prove the round trip |
| low | The member's target page names the chosen model in a note the section already escapes, so an identifier carrying an HTML-special character is escaped twice and the page shows `model-a&amp;b` where it should show `model-a&b` | `rust/src/server/member_surface.rs`, `client_target_body` against `section` | Name the model once and let the section escape the note once |

### The M055 closure's own findings

The M055 closure record left two low findings open. The audit closed the
second one: the refusal a member sees when their account has no authorized
model was rendered live on an instance whose member had none, and it named the
condition without naming a model. The first remains open, and this milestone
closes it, because the divergence it was hiding needed an origin that carries
a path prefix to become visible.

### Why the closed milestone's verification missed them

M055's verification was careful and it was aimed at the wrong thing. It
proved the member's rendering names the declared origin, an authorized model,
and the environment variable, and that it names no secret; it compared the
operator's eleven rendered snippets byte for byte before and after the change.
It did not compare the two paths' *base-URL root*, because no renderer reads
that field, so the eleven snippets are identical whichever rule derives it.
The member path was exercised on one instance with one bare origin, and the
divergence only appears on an origin that carries a path prefix. The closure's
own "not verified" note — that the member path was exercised against one
declared origin — was the open edge the defect hid behind.

The chooser escaped rather than encoded. The M055 capture read the eleven
rendered configurations, which do not include the model chooser; the chooser
lives on the target page, and the capture opened each target page and checked
the configuration it carried, not the link that chose the model. The
identifier set at the time carried no reserved character, so the link was
correct by accident, and nothing asserted the query value's encoding.

The defence the M055 guard provides — that the member path never resolves a
LAN base URL and never carries a resolved key — is unchanged by this
milestone and is kept.

## 4. Invariants that must not regress

- The operator's command-line output is byte-identical to what it was, apart
  from the `opencode` renderer's own wall-clock warning line, which carries a
  timestamp and is not part of the rendered configuration. The operator's
  eleven rendered configurations must not change by one character, and the
  operator's base-URL root must keep its current value on every path that
  produces one.
- A member-facing configuration names the origin this instance declares for
  its public surface, never the integration resolver's LAN fallback, and
  never a resolved credential.
- A member-facing configuration names only models the member may call.
- The member surface stays server-rendered and script-free, and it is served
  under the public content security policy.
- The public site's routes, pages, figures, vocabulary, and disclosure
  boundary are unchanged.
- The request path's reads and writes are unchanged. This milestone reads a
  model list and renders a link; it writes nothing.
- The base-URL root means the same thing on every path that carries one. A
  context that carries a root carries the root of its own base URL.
- A member's model chooser link resolves to the model the member chose. The
  value that reaches the server is the value the server filters against.
- Session, CSRF, transport, origin, and throttle rules are unchanged.

## 5. Scope

### In scope

- One derivation of the base-URL root, shared by every context that carries
  one, including the member's.
- The member's context derives its root from its own normalised base URL, so
  that a prefix-bearing declared origin yields the root above the prefix.
- The member's model chooser encodes the chosen model as a query value, using
  the encoder the module already holds.
- The member's target page names the chosen model once. The note that names
  it is escaped by the section that carries it, so the note names the model
  as it is.
- The tests that pin both, and the guard that keeps the member path from
  growing a second derivation.
- The documentation that states the rule and the encoding.

### Explicitly out of scope

- Deleting the base-URL root from the contexts. The field is unread today,
  and this milestone closes the divergence rather than the field: the
  operator's contexts carry it, the operator's closed-scope evidence asserts
  it, and a later milestone that renders a root inherits the shared
  derivation. Removing the field is a separate decision with its own
  evidence.
- Rendering a base-URL root on any page. No renderer reads the field today,
  and adding one would change what a member sees.
- Changing the operator's LAN-derived root, the operator's advertised base
  URL, or the operator's command-line output in any respect.
- The member's model list, its authorized projection, and the refusal a
  member sees when their account has no authorized model.
- The member's credential handling, the eleven renderers, the portable
  client-configuration crate, and the documentation topic's wording.
- A new route, a public page, a stored value, a migration, and a
  configuration leaf.

## 6. Required production changes

**One root derivation.** Add a single derivation in
`rust/src/operations/integrations.rs` that takes a base URL and returns its
root: the base URL without its `/v1` suffix, and the base URL itself when it
does not carry that suffix. Every production site that fills a
`base_url_root` fills it through that one function, including the member's
context, which applies it to the normalised base URL it already holds rather
than to the raw origin.

The operator's four sites keep the values they produce today: the local
contexts pair `http://{host}:{port}/v1` with `http://{host}:{port}`, the
remote context strips the suffix from the advertised base URL, and the
override path strips it from the trimmed URL it stores. The change is that
the rule now has one home, so a future edit cannot make one path disagree
with another.

The member's context is the only behavioural difference: for a declared
origin of `https://gateway.example` the root stays `https://gateway.example`,
and for a declared origin of `https://gateway.example/prefix/v1` the root
becomes `https://gateway.example/prefix` instead of the API root the current
code produces. Nothing renders the field, so no member-visible rendering
changes.

**The encoded chooser.** In `rust/src/server/member_surface.rs`, the member's
model chooser must build its query value with the module's own `urlencode`
rather than with HTML escaping alone. The link's text keeps its HTML
escaping; the link's query value is percent-encoded. The encoder's output
contains no character that needs HTML escaping, so the encoded value is
placed in the attribute as it stands.

The server's read is unchanged: it decodes the query and filters the decoded
value against the member's own authorized list. The milestone changes the
bytes on the wire, not the rule that decides what a member may choose.

**The note's escaping.** The member's target page states which model its
configuration names. The section that carries that note escapes it, so the
note must name the model as it is; escaping the model before the note is
built escapes it twice, and an identifier holding an HTML-special character
is then shown in its escaped form. The note names the model once and the
section escapes it once. The page's own code block and the chooser's link
text were already escaped exactly once and are unchanged.

## 7. Ordered work packages

### Work package A — One derivation of the base-URL root

Intent: make the root mean one thing on every path that carries one.

Required changes: add the shared derivation to
`rust/src/operations/integrations.rs` and route every production site that
fills a `base_url_root` through it — the two local operator contexts, the
remote operator context, the override path, and the member's context. The
member's context applies the derivation to its normalised base URL. No
context's shape changes and no field is removed.

Acceptance evidence: the two local operator contexts still pair
`http://{host}:{port}/v1` with `http://{host}:{port}`; the remote context
still strips the `/v1` suffix from the advertised base URL; the override path
still stores the same trimmed URL and the same root; and the member's context
for a bare origin still yields the origin as its root.

### Work package B — The encoded model chooser

Intent: a member's chooser link resolves to the model the member chose.

Required changes: in `rust/src/server/member_surface.rs`, encode the chosen
model with the module's `urlencode` when it is written into the target page's
query string, and keep the link's own text HTML-escaped.

Acceptance evidence: a model identifier carrying `&`, `+`, `#`, `%`, a space,
and a non-ASCII character each produce a link whose query value decodes back
to the identifier; the member's page for that model names the model; and a
model the member may not call is still refused by the server's own filter.

### Work package C — The tests and the guard

Intent: keep the two corrections from being undone.

Required changes: add unit tests in `rust/src/operations/integrations.rs` for
the member context's root across a bare origin, a trailing-slash origin, a
`/v1` origin, and a `/prefix/v1` origin, and a test that the member context
and the operator's context agree on the root for the same base URL. Add a
test in `rust/src/server/member_surface.rs` for the encoded chooser and its
round trip. Extend the tooling guard
`tests/tooling/test_member_client_configuration.py` so that it fails when the
member's context derives a root by its own expression instead of through the
shared derivation, and so that it fails when the member's chooser writes a
query value without the encoder.

Acceptance evidence: the guard fails against a deliberate perturbation that
replaces the shared derivation with a local expression in the member's
context, and against a deliberate perturbation that drops the encoder from the
chooser; both perturbations are reverted and the tree is confirmed clean.

### Work package D — The live capture

Intent: show the corrected behaviour on a real instance, including the case
the divergence hid behind.

Required changes: none beyond the capture.

Acceptance evidence: on an isolated operator-public instance whose declared
public origin carries a path prefix, the member's eleven configurations name
the normalised API root of that origin and no LAN address; the context's root
is the root above the prefix and is the same value the operator's context
derives for the same base URL; and the operator's eleven command-line
snippets, rendered by the binary at the baseline commit and by the binary at
the implementation commit against the same configuration, are byte-identical
with matching digests once the renderer's own wall-clock warning timestamp is
normalised out.

## 8. Failure, cancellation, restart, contention semantics

The milestone changes a derivation and a link. Neither touches a request's
lifecycle.

Duplicate delivery: not applicable. The milestone renders a configuration and
a link; it writes nothing and delivers nothing.

Cancellation races: not applicable. The render reads the member's authorized
model list, and the read's own rules are unchanged.

Restart: not applicable. Nothing is persisted and no state is held.

Partial persistence failure: not applicable. Nothing is persisted.

Stale state: unchanged. A model list that cannot be read is still a refusal
rather than an empty list.

Contention and resource release: unchanged. The render holds the runtime
lease only for the duration of the policy read.

Malformed input: the member's target page reads one caller-controlled query
value, the model. The encoded value decodes to the same identifier it
encoded, so a member cannot smuggle a second parameter through the model
value, and the server's own filter still decides whether the decoded model is
one the member may call. An identifier that decodes to nothing the member may
call renders the page without a chosen model, as it does today.

Unauthorised input: the member's models are the principal's own authorized
projection, and the encoding changes no authority.

## 9. Compatibility and migration

No migration, no stored state, and no configuration leaf. The schema chain is
unchanged.

No rendered configuration changes. The operator's command-line output is
unchanged byte for byte apart from the `opencode` renderer's own wall-clock
warning line, and the member's eleven configurations name the same origin, the
same model list, and the same environment variable they named before.

Three behaviours change, and none is visible in a shipped rendering:

- The base-URL root a context carries is derived by the shared rule. The
  member's root for a prefix-bearing declared origin changes from the API
  root to the root above the prefix, which is the value the operator's path
  has always produced for the same base URL. The field is unread today, so
  no output depends on it.
- A model chooser link's query value is percent-encoded. A link whose value
  carried no reserved character is unchanged; a link whose value carried one
  now resolves to the model the member chose instead of to a truncated or
  altered parameter.
- The note that names the chosen model is escaped once instead of twice. A
  model identifier carrying an HTML-special character is rendered as the
  identifier itself, where it previously rendered in its escaped form; the
  shipped catalogue contains no such identifier, so no shipped page changes.

A client that follows a member's chooser link keeps working, and one that
copied a link by hand from a page whose identifier carried a reserved
character now resolves correctly.

## 10. Required tests

- Unit test in `rust/src/operations/integrations.rs`: the member context's
  root for a bare origin, a trailing-slash origin, a `/v1` origin, and a
  `/prefix/v1` origin, each equal to the shared derivation applied to the
  member's own base URL.
- Unit test in `rust/src/operations/integrations.rs`: the member context and
  the operator's context agree on the root for the same base URL.
- Unit test in `rust/src/operations/integrations.rs`: the operator's local
  and remote contexts still produce the roots they produced before, so the
  operator's output cannot have moved.
- Unit test in `rust/src/server/member_surface.rs`: the chooser's query value
  is percent-encoded, and it decodes back to the model identifier for
  identifiers carrying `&`, `+`, `#`, `%`, a space, and a non-ASCII character.
- Integration test in `rust/tests/public_member_surface.rs`: the member's
  target page for a model whose identifier carries a reserved character
  renders that model, and the link the page carries resolves to it.
- Tooling test in `tests/tooling/test_member_client_configuration.py`: the
  member's context derives its root through the shared derivation, and the
  member's chooser encodes its query value.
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
cargo test --manifest-path rust/Cargo.toml --test operations_o005 -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

The closure record must state which of these commands were actually run.

## 12. Documentation updates

- `rust/src/operations/integrations.rs`: the shared derivation's own
  documentation states what a base-URL root is and that every context that
  carries one uses it.
- `docs/api-reference.md`: the member's client-configuration section states
  that the rendered base URL is the instance's declared public origin and
  that a model in the chooser is carried as an encoded query value.
- `plans/subsystems/public-deployment-roadmap.md`: this milestone's status
  row when it closes.
- `plans/registry.md`: this milestone's status.
- `CHANGELOG.md`: an entry naming the corrected root derivation and the
  encoded chooser.
- `AGENTS.md`: a convention line, if the milestone introduces a rule a later
  change would break — the base-URL root has one derivation, and the member's
  chooser encodes its query value.

## 13. Acceptance criteria

- Every context that carries a base-URL root derives it through one shared
  rule, and the operator's contexts produce the values they produced before.
- The member's context derives its root from its own normalised base URL, so
  a declared origin of `https://gateway.example/prefix/v1` yields the root
  `https://gateway.example/prefix`, the same value the operator's context
  yields for that base URL.
- The member's model chooser writes an encoded query value, and the value the
  server decodes is the model the member chose, for every identifier shape.
- A member's eleven rendered configurations are unchanged by this milestone.
- The operator's eleven rendered configurations are byte-identical to what
  they were, with matching digests, apart from the `opencode` renderer's own
  wall-clock warning timestamp.
- The member's pages remain server-rendered and script-free, and the public
  site's routes, pages, and figures are unchanged.
- No route, stored value, migration, configuration leaf, or public page was
  added.

## 14. Stop conditions

Stop and report rather than improvise when: the shared derivation cannot
express the operator's LAN-derived root without changing the operator's
rendered output; the member's context cannot derive its root from its own
normalised base URL without changing the base URL the member's configurations
name; encoding the chooser's query value would change the model the server
filters against, or would need a second parameter the query does not have;
the guard would have to reach into the operator's command-line path to hold;
the scope grows into a rendered root, a deleted field, a new route, a new
stored value, or a change to the operator's output.

## 15. Closure evidence required

The closure record must contain, with every code citation written as a
`path:line` that resolves inside the repository: the exact baseline and the
exact implementation commit; the member context's root for a bare origin, a
trailing-slash origin, a `/v1` origin, and a `/prefix/v1` origin, each
measured against the shared derivation; the operator's contexts' roots before
and after, with the operator's eleven rendered snippets compared byte for
byte between the baseline binary and the implementation binary against the
same configuration, with matching digests; the member's eleven configurations
captured live from an isolated operator-public instance whose declared public
origin carries a path prefix, showing the normalised API root and no LAN
address; the captured target page for a model whose identifier carries a
reserved character, with the encoded link and the decoded value that reached
the server; the list of verification commands that were actually run with
their results; the tooling guard's failure against each of its two
perturbations, both reverted; the M055 closure's own open finding that the
member path was exercised on one declared origin, stated as closed by the
second instance; and an explicit statement of what was not verified.

## 16. Handoff notes

The parent session does the work. Subagents are unreliable on this codebase.

Rust tests are serial. Never run the tooling suite beside a cargo build.

The operator's command-line output is a byte-for-byte promise that M055's
closure measured with digests. Any change to how a root is derived must keep
that promise, and the before-and-after comparison is the evidence, not an
assertion.

`base_url_root` is unread in production today. That is why the divergence was
invisible, and it is why the fix is invisible too. The milestone's value is
that the field can now be read safely: one derivation, four operator sites and
one member site agreeing on it.

The member's model list is the principal's own authorized projection. The
chooser links into it, and the server filters the requested model against it
before anything renders. Encoding the query value changes the bytes on the
link, not that filter.

The declared public origin is `[registration].base_url` read through
`ServerState::public_origin()`. It is not the integration resolver's LAN
fallback, and the M055 guard that keeps the two apart is kept.

The M055 closure record and the M055 plan are not rewritten by this
milestone. This plan references them, corrects what they got wrong in its own
scope, and carries the new evidence.
