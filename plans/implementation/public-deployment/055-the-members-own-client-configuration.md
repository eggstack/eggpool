# Public Deployment Milestone 055 — The member's own client configuration

Status: implemented

Repository baseline: `c7a80697` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-55--the-members-own-client-configuration`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` (accepted; the public
  surface is a distinct surface with its own gates)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (accepted; the public surface owns its pixel design system)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (accepted; the public surface carries no client program)
- None other is required: the milestone adds no public route, no published
  figure, no disclosure dimension, and no stored state.

Primary class: capability

## 1. Objective

Give a member of an operator-public instance a ready-to-use client
configuration for the supported coding harnesses, rendered from the member's
own authorized models and the origin the instance declares for its public
surface.

Eleven client targets are already implemented and already render a correct
configuration. They are reachable only through the operator's command-line
tool, against the operator's configuration file, with the operator's key, and
against a LAN address. A member has none of those three things. The public
documentation tells the member to run the command anyway.

This milestone puts the rendering where the member is. The member opens a
page on the instance they are already signed in to, picks their harness, and
copies a configuration that names this instance's public base URL, this
member's own authorized models, and the environment variable their key
belongs in. The server never resolves, stores, or writes a secret into that
text.

## 2. Why this milestone is ready

No decision is outstanding. ADR-0019 keeps the member surface a distinct
surface, ADR-0026 gives it a design system to render in, and ADR-0028 keeps it
free of a client program. M005, M015, M017 and M054 are closed, so the public
site, the operator-stored site content, the code-owned documentation, and the
member surface all exist. The client renderers, the target vocabulary, and
the declared public origin all exist. The milestone adds no route to the
public site, publishes no figure, stores no state, and needs no migration.

The one open question this milestone answers is not architectural: it is
whether a member-facing configuration may carry a resolved secret. It may
not, and this milestone makes that a written invariant rather than a property
of the operator path. The base-URL source is likewise decided rather than
open: the origin the operator declares, through the projection the public
surface already uses, not the integration resolver whose fallback is a LAN
address.

## 3. Current implementation evidence

- The target vocabulary is eleven variants — opencode, claude-code, aider,
  codex, qwen-code, kilo, continue, cline, roo-code, goose, openhands — with
  a renderer for each
  (`rust/src/operations/integrations.rs`, `Target` and `render_target`).
  Three of them require an explicit model id.
- The renderers are reachable only through the operator-local command
  `eggpool configsetup` (`rust/src/runtime.rs`, `configsetup`). That
  command reads the operator's configuration file and resolves the operator's
  key through `resolve_server_key`; it takes no credential argument, and
  `ConfigsetupArgs` has no key flag
  (`rust/src/cli.rs`, `ConfigsetupArgs`).
- The operator path derives the base URL from the machine's LAN address and
  the configured port, not from the origin the instance declares for its
  public surface (`rust/src/operations/integrations.rs`, `build_context`
  and `build_endpoint_context`, `detect_lan_ip`).
- `Target::contains_secret` marks every target except codex and opencode as
  carrying the resolved secret inside the rendered artifact.
- The portable client-configuration crate renders only codex and opencode
  (`rust/crates/eggpool-client-config/src/adapter.rs`, `ClientTarget`).
  The other nine shapes live only in the runtime module.
- A member-scoped, secret-free profile already exists:
  `GET /api/integrations/v1/profile` (`rust/src/server/mod.rs`) returns
  `AgentIntegrationProfileV1` — a base URL, the authorized model
  projections, and a capability set — and its response carries no key
  (`rust/src/server/health.rs`, `integration_profile`). Its base URL comes
  from `resolve_advertised_base_url`, which is the configured
  `[integrations].advertise_base_url` when the operator set one and a
  detected LAN address otherwise, because the function falls back to the LAN
  before it fails (`rust/src/operations/integrations.rs`,
  `resolve_advertised_base_url`, `detect_lan_ip`). It is not the origin the
  public site publishes.
- The origin a public surface may publish is already projected, and it is a
  different value: `ServerState::public_origin()` is
  `[registration].base_url` with its trailing slash stripped, and `None`
  when the operator declared none (`rust/src/server/mod.rs`). The robots
  document and the page head are its only readers today
  (`rust/src/server/public_site.rs`).
- The public documentation topic `clients` instructs the reader to run
  `eggpool configsetup` and lists the eleven targets
  (`rust/src/public_site_docs.rs`, the `clients` topic).
- The member navigation has no entry for a client configuration
  (`rust/src/server/member_surface.rs`, `render_member_navigation`).

## 4. Invariants that must not regress

- A member-facing configuration never contains a resolved secret. The
  rendered text carries the name of an environment variable, never a key.
- The operator's command-line path is unchanged. It keeps resolving the
  operator's key, keeps its LAN-derived base URL, and keeps its lifecycle
  actions. This milestone adds a member path beside it, not a change to it.
- The rendered base URL is the origin the operator declared for this
  instance, not a LAN address and not the listen address. It is
  `[registration].base_url` read through `ServerState::public_origin()`,
  the one origin every absolute public URL on this instance already uses. A
  configuration a member copies must work from outside the operator's
  network, so the resolver that feeds the operator's command-line path is
  never the member path's source.
- The rendered model list is the member's own authorized models, from the
  same policy snapshot the request path enforces. A model the member may not
  call never appears.
- The member surface stays server-rendered and script-free, so it stays
  servable under the public content security policy.
- The public surface's pixel design system stays code-owned. The member page
  adds no colour, no font, and no raised element.
- A newly issued credential is shown once and never again. Nothing here
  changes that, and nothing here re-reads an issued credential.
- No configuration leaf, no migration, no stored state, and no new public
  path are added.

## 5. Scope

### In scope

- A narrow client-snippet context that carries the declared public origin,
  the credential placeholder, and the model list, separate from the
  operator's `IntegrationContext`, which also carries file paths and
  mutation flags that mean nothing for a member.
- The member's authorized model projection for the snippet, read from the
  same policy snapshot the inference path uses.
- Two member routes: an index that lists every target with its rendered
  configuration, and a per-target page. The target vocabulary is the fixed
  eleven; an unknown target answers the same not-found response as any
  other unknown path.
- The corrected `clients` documentation topic, which tells a member where
  the configuration page is and keeps the operator's command-line tool
  documented as the operator's own path.
- A tooling guard that keeps a member-facing rendered configuration free of
  a resolved secret and free of a LAN-derived base URL.

### Explicitly out of scope

- Writing a configuration into a client on the member's machine. That is
  the operator's lifecycle command and it stays operator-only.
- Creating, listing, resolving, or re-showing a credential. The credential
  page is unchanged.
- Changing the eleven renderers' output shape. Each target keeps the shape
  its client expects.
- The portable client-configuration crate's scope. It stays codex and
  opencode; the nine operator shapes are not ported into it.
- A chat or playground surface.
- Any public route, any published figure, and any change to the operator
  console.
- An environment file, a setup script, or a one-line installer.

## 6. Required production changes

**Module ownership.** The client renderers stay in
`rust/src/operations/integrations.rs`, which already owns the target
vocabulary and the runtime's client-integration behaviour. A narrower
snippet context is introduced beside `IntegrationContext`; the renderers
take the narrow context, and the operator path converts its context into one.
The portable crate is not widened.

**The member context.** The snippet context carries the declared public
origin and its API root, the credential placeholder, and the member's model
list. It carries no configuration path, no host, no port, and no mutation
flag, because a member context has none of those and a field that is always
meaningless invites a reader to trust it.

**The base URL.** The origin is `ServerState::public_origin()`, the
`[registration].base_url` leaf this instance already publishes, never
`resolve_advertised_base_url` and never `detect_lan_ip`. An instance that
declared no origin renders no configuration and says so, because a
configuration naming a guessed origin is worse than none. The API root is
the origin with `/v1` appended, formed by the same
`normalize_advertise_base_url` rule the operator leaf uses: a bare origin
gains `/v1`, an origin already ending in `/v1` — including a reverse-proxy
prefix such as `/prefix/v1` — is kept, and an origin carrying any other path
is refused rather than rewritten. The member profile endpoint
`/api/integrations/v1/profile` keeps its current resolver; changing it is a
separate milestone, and this one neither reads nor changes it.

**The placeholder.** One placeholder token is used everywhere, naming the
environment variable the member's key belongs in: the name
`EGGPOOL_API_KEY`, held in one code-owned constant beside the snippet
context in `rust/src/operations/integrations.rs` and reused by every
target, because the operator path already renders that name for the two
targets that carry no secret and the documentation names it too. For a
target whose client reads an environment variable, the rendered text is
that variable's name and
the client resolves it. For a target whose client has a settings field, the
rendered text carries the same variable name and the page says plainly that
the member pastes their key into that field. The page never shows the
member's key, because the server does not have it.

**The member page.** The index renders one section per target: the target's
name, the client it configures, the rendered configuration, and the note
that says where the key goes. The per-target page renders one target. Both
render in `rust/src/server/member_surface.rs`, the module that owns the
member surface, and both go through the one existing gate,
`member_surface::public_member_page`: an administrator keeps the console and
a closed instance keeps its console member surface. The member navigation
gains one destination through `MEMBER_DESTINATIONS`, a fixed-arity array,
so adding an entry changes that constant's type as well as its rendering.

**The documentation topic.** The `clients` topic keeps its place in the
code-owned vocabulary and its path. Its words change: a member is told that
the instance renders a configuration for them and where to find it, and the
operator's command-line tool is described as the operator's own path rather
than as the reader's.

**Security and authorization.** The member routes read the session's
principal. The model list is the principal's own authorized projection. The
page is behind the same session gate, the same transport refusal, and the
same origin rules as every other member route. The rendered text contains
no session value and no credential.

## 7. Ordered work packages

### Work package A — A narrow client-snippet context

Intent: give the renderers a context that means what a member's context
means, without inheriting the operator path's file and mutation fields.

Required changes: introduce the snippet context in
`rust/src/operations/integrations.rs`; change the eleven renderers to take
it; give the operator path a conversion from its existing context; keep
every renderer's output shape byte-identical for the operator path.

Acceptance evidence: the operator's existing configuration tests pass
unchanged and assert the same rendered text; a unit test shows the snippet
context carries no configuration path, host, port, or mutation flag.

### Work package B — The member's authorized model projection

Intent: the configuration names the models this member may actually call.

Required changes: read the member's model-policy snapshot through the same
service the inference path reads, project it to the snippet context's model
shape, and refuse to render when the snapshot cannot be read rather than
rendering an empty or a stale list.

Acceptance evidence: a member with two authorized models sees those two and
no other; a member with a snapshot that cannot be read sees a refusal and
not an empty configuration; an instance that declared no public origin sees
a refusal and not a configuration with a listen address in it.

### Work package C — The member's client-configuration pages

Intent: the member reaches a configuration they can copy.

Required changes: add the index and per-target member routes; add the member
navigation destination; render the index as one flat section per target in
the member surface's design language; render the per-target page as one
section; carry the member's session CSRF token on any form the page
contains, and add no form if it needs none.

Acceptance evidence: the index and the per-target page both render under the
member shell with the public stylesheet and the projected palette; every one
of the eleven targets renders; the three targets that require a model render
with a chosen model; an unknown target answers the uniform not-found
response; an administrator keeps the console on these paths and a closed
instance keeps the console member surface.

### Work package D — The corrected documentation topic and the guard

Intent: stop the documentation instructing a member to run a command they
cannot run, and keep it that way.

Required changes: rewrite the `clients` topic's text; add a tooling guard
that fails when the topic names the operator's command as the member's
path; add a tooling guard that fails when a member-facing rendered
configuration carries a resolved secret, and when the member path reaches
for `resolve_advertised_base_url` or `detect_lan_ip` instead of the declared
public origin.

Acceptance evidence: the guard fails against a topic that names the
operator's command as the reader's path; the guard fails against a renderer
that emits a resolved key; the six-topic vocabulary and the seven
documentation paths are unchanged.

### Work package E — Live capture and the verification matrix

Intent: prove the copied configuration actually works.

Required changes: none beyond the capture.

Acceptance evidence: on an isolated operator-public instance, a registered
member signs in, opens the client-configuration page, copies the codex and
cline configurations, and each names the origin the instance declares for
its public surface, an authorized model, and the key's environment variable;
a request made with that configuration and the member's key reaches the
instance; the
captured pages are read at a desktop width and at a phone width.

## 8. Failure, cancellation, restart, contention semantics

The page is a read. A concurrent member browsing the page while the routing
policy reloads sees the snapshot its own read observed; the page never mixes
two generations, because the model projection is read once.

If the instance declared no public origin, or the declared origin cannot be
normalized to an API root, the page refuses with the instance's own refusal
wording rather than rendering a configuration with a guessed origin. If the
model policy snapshot cannot be read, the page refuses. Neither failure
renders a partial configuration, because a configuration that names the
wrong origin or the wrong model is worse than no configuration.

The page holds no lock, opens no transaction it does not close, and writes
nothing, so a cancelled request leaves no state and a restart leaves no
state. There is no partial publication: the configuration is rendered whole
or not rendered.

## 9. Compatibility and migration

No migration. No stored state. No configuration leaf. No change to the
operator's command-line behaviour, to the portable crate, to the inference
path, to `/api/integrations/v1/profile`, or to the public site's routes,
figures, or vocabulary.

The documentation topic's words change, which is a content change in a
code-owned document and not a contract change. The tooling guard that pins
the six-topic vocabulary and the seven documentation paths keeps passing
unchanged.

## 10. Required tests

- Unit tests in `rust/src/operations/integrations.rs`: every one of the
  eleven targets renders from the snippet context; the rendered text names
  `EGGPOOL_API_KEY` and never a resolved key; the rendered base URL is the
  supplied origin and not a listen host.
- Unit tests for the API root: a bare declared origin gains `/v1`, an origin
  already ending in `/v1` is kept, a prefixed `/v1` is kept, and an origin
  carrying any other path is refused.
- Unit test: the operator path's rendered output is unchanged for all
  eleven targets.
- Integration tests in `rust/tests/public_member_surface.rs`: a member
  reaches the index and a per-target page; the pages carry the public
  stylesheet and the projected palette; every target renders; an unknown
  target is the uniform not-found response; an administrator keeps the
  console; a closed instance keeps the console member surface; a member
  sees only their own authorized models; an instance with no declared public
  origin sees a refusal; both pages render through the single existing
  member-surface gate.
- Tooling test in `tests/tooling/`: the documentation topic does not name
  the operator's command as the member's path, and a member-facing
  renderer does not emit a resolved key or a LAN-derived base URL.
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

- `rust/src/public_site_docs.rs`: the `clients` topic's text.
- `plans/subsystems/public-deployment-roadmap.md`: this milestone's status
  row when it closes.
- `plans/registry.md`: this milestone's status.
- `CHANGELOG.md`: an entry naming the member configuration page.
- `AGENTS.md`: a convention line stating that a member-facing
  configuration carries an environment variable and never a resolved key,
  and that its base URL is the declared public origin rather than the
  integration resolver's LAN fallback.

## 13. Acceptance criteria

- A member of an operator-public instance reaches a page that renders a
  client configuration for each of the eleven supported targets.
- Every rendered configuration names this instance's declared public origin
  and the name of the environment variable the member's key belongs in.
- No rendered configuration contains a resolved credential.
- Every model named in a rendered configuration is one the member may call.
- The three targets that require an explicit model render with one.
- The page is server-rendered and carries no client program.
- The operator's command-line path renders exactly what it rendered before.
- The documentation no longer tells a member to run the operator's command.
- The portable client-configuration crate's scope is unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: the instance declares no public
origin, or the only origin available is a LAN or listen address; the
member's model projection cannot be read; a renderer would have to change
its output shape to carry a
placeholder; making the snippet work would require widening the portable
crate's contract; the public surface would need a new route or a new
palette role; the operator's command-line output would change; or the scope
grows into a playground, a credential surface, or an installer.

## 15. Closure evidence required

The closure record must contain, with every code citation written as a
`path:line` that resolves inside the repository: the exact baseline and the
exact implementation commit; the rendered configuration for each of the eleven
targets, captured from a live member session on an isolated operator-public
instance, with any resolved secret demonstrably absent; the live proof that
a request made with a copied configuration and the member's key reaches the
instance; the captured page at a desktop width and at a phone width, read
before the record is written; the operator path's rendered output before
and after, shown to be identical; the list of verification commands that
were actually run with their results; the tooling guard's failure against
the two forbidden states; and an explicit statement of what was not verified.

## 16. Handoff notes

The parent session does the work. Subagents are unreliable on this codebase.

Rust tests are serial. Never run the tooling suite beside a cargo build.

`rust/src/operations/integrations.rs` holds both the operator path and the
new member path, so a change there is a change to a file the operator
depends on. Keep the operator path byte-identical and prove it.

The two base-URL sources look interchangeable and are not.
`resolve_advertised_base_url` prefers `[integrations].advertise_base_url`
and then a detected LAN address; `ServerState::public_origin()` is
`[registration].base_url` and can be absent. The member path reads only the
second, and an absent origin is a refusal, never a fallback.

The public design system is `rust/src/public_site.rs::SITE_CSS`. A member
page that needs a rule the member stylesheet does not have adds one there;
it does not add a colour of its own and it does not add a raised element.

The credential page is unchanged. A configuration page that implies the
server holds the member's key is wrong; the server does not, and the page
must say where the key goes rather than showing one.
