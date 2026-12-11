# Public Deployment Milestone 055 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/055-the-members-own-client-configuration.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-55--the-members-own-client-configuration`

Repository baseline reviewed: `23e5638f` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `2e9a1a6f` — the implementation commit for M055: it carried the narrow
  client-snippet context, the eleven renderers' new parameter, the member's
  two routes, the corrected client-setup documentation topic, the tooling
  guard, and the documentation. The change set was created from `23e5638f`
  on branch `feat/routing-exposure-provider-family-correction`. The
  untracked capture tree and `mock.pid` are development artefacts and are
  not part of the change set.

## 1. Executive finding

Milestone 055 is closed. The eleven client configurations already existed,
and they were unreachable by the only person who needed them. They were
reachable through the operator's command-line tool, against the operator's
configuration file, with the operator's key, and against a LAN address; the
public client-setup documentation then told a member to run that command
anyway. A member of an operator-public instance had no way to obtain a
configuration for their own harness that pointed at the instance they were
already signed in to.

The milestone adds a member path beside the operator's path rather than a
second set of renderers. A narrow snippet context carries the declared
public origin, the credential reference, and the member's model list; the
eleven renderers now read that context instead of the operator's wider one,
and the operator's context converts into it field for field. The credential
is carried as a type-level distinction — a resolved key or the name of an
environment variable — so the member path cannot carry a key even by
accident: the member renderer refuses a context that holds one.

The member's two pages render every target from the origin the instance
declares for its public surface, which is `[registration].base_url` read
through the one origin every absolute public URL on the instance already
uses. The integration resolver's LAN fallback is never the member path's
source, so a configuration copied on a laptop still works from outside the
operator's network. The model's list is the member's own authorized
projection, read from the same policy snapshot the request path enforces,
and a snapshot that cannot be read is a refusal rather than an empty list.

The operator's path is unchanged. It keeps resolving the operator's key, it
keeps its LAN-derived base URL, and it keeps its lifecycle actions. This
was measured rather than argued: the eleven operator snippets were rendered
by the binary at the baseline commit and by the binary at the implementation
commit, against the same configuration, and all eleven are byte-identical.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A member reaches a page that renders a configuration for each of the eleven supported targets | rust/src/server/member_surface.rs:1239 | pass | The live index carried eleven target links, and each target has its own page at rust/src/server/member_surface.rs:1274. |
| Every rendered configuration names the instance's declared public origin | rust/src/server/member_surface.rs:1151 | pass | The only base URL in the live page was `http://127.0.0.1:11893/v1`, the declared origin, never a LAN address. |
| Every rendered configuration names the environment variable the member's key belongs in | rust/src/operations/integrations.rs:128 | pass | The live index named `EGGPOOL_API_KEY` twenty-two times and named no other credential. |
| No rendered configuration contains a resolved credential | rust/src/operations/integrations.rs:1012 | pass | The member renderer refuses a resolved credential outright, and the captured page carried no key-shaped string. |
| Every model named in a rendered configuration is one the member may call | rust/src/server/member_surface.rs:1124 | pass | The list is the member's own authorized projection from the policy snapshot the request path enforces. |
| The three targets that require an explicit model render with one | rust/src/server/member_surface.rs:1190 | pass | A target that requires a model and has none is listed with its note rather than rendered with a wrong model. |
| The page is server-rendered and carries no client program | rust/src/server/member_surface.rs:97 | pass | The member document renders through the existing shell, and the member surface is served under the public content security policy. |
| The operator's command-line path renders exactly what it rendered before | rust/src/operations/integrations.rs:221 | pass | All eleven operator snippets were rendered by the baseline binary and the implementation binary against the same configuration; all eleven are byte-identical, with matching SHA-256 digests. |
| The documentation no longer tells a member to run the operator's command | rust/src/public_site_docs.rs:205 | pass | The clients topic now points the reader at the instance's own page; the tooling guard fails if the operator's command returns to the member's path. |
| The portable client-configuration crate's scope is unchanged | rust/crates/eggpool-client-config/src/codex.rs:18 | pass | The narrow context lives in EggPool's own operations module, and the crate still owns its own environment-variable constant. |
| A member's configuration is the one the member's key works against | rust/tests/public_member_surface.rs:860 | pass | A request made with the member's own credential against the instance's declared origin reached the instance and was recorded. |

## 3. Production implementation evidence

- The narrow context: `rust/src/operations/integrations.rs:165` declares
  `SnippetContext`, and `rust/src/operations/integrations.rs:132` declares
  `SnippetCredential`, whose two variants are a resolved key and the name of
  an environment variable. The distinction is a type, not a flag, so a
  member context cannot hold a key.
- The operator's conversion: `rust/src/operations/integrations.rs:221`
  builds the equivalent narrow context from the operator's wider one,
  copying the base URL, the base URL root, the resolved key, and the model
  list field for field.
- The member's context: `rust/src/operations/integrations.rs:994` builds a
  member context from the declared public origin, normalising it to the
  API root and bounding it by the same advertised-base-URL limit the
  operator's path uses.
- The member's renderer: `rust/src/operations/integrations.rs:1012` refuses a
  resolved credential and refuses a target that requires a model when no
  model is given, and otherwise renders through the same eleven renderers
  the operator's path uses.
- The operator's call sites: `rust/src/runtime.rs:2541`,
  `rust/src/runtime.rs:2587`, `rust/src/runtime.rs:2711`, and
  `rust/src/runtime.rs:2756` pass the narrow context; no other operator
  behaviour changed.
- The member's pages: `rust/src/server/member_surface.rs:1124` reads the
  member's authorized models, `rust/src/server/member_surface.rs:1151`
  builds the member's context from the declared origin,
  `rust/src/server/member_surface.rs:1190` renders every target,
  `rust/src/server/member_surface.rs:1239` and
  `rust/src/server/member_surface.rs:1274` are the two routes, and
  `rust/src/server/member_surface.rs:1345` is the refusal an instance with
  no declared origin renders.
- Routing: `rust/src/server/mod.rs:1569` and `rust/src/server/mod.rs:1570`
  mount the two member routes, and `rust/src/server/middleware.rs:353` puts
  them behind the existing session gate.
- Documentation: `rust/src/public_site_docs.rs:197` declares the clients
  topic and `rust/src/public_site_docs.rs:205` carries the text that points
  the reader at the member's own page.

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

### The operator's rendered output, before and after

The operator's eleven snippets were rendered twice: once by the binary
built at the baseline commit `23e5638f` and once by the binary built at the
implementation commit `2e9a1a6f`, each against the same isolated
configuration and its own fresh database, with `--no-clipboard
--print-secret` and, for the one target that delivers to the clipboard,
the clipboard read back. All eleven outputs are byte-identical, and their
SHA-256 digests match one for one:

```text
opencode     9d804b3c63ab4d9da3daf8a9a90eb25f5f73454aae6e3723b2d729b6bb200647
claude-code  8838343865583ee1e2721325455d34c8e19b3e00fd782079c4b27d307e6d503a
aider        b457c35be2338980c9a260c5d677b80ea4466fb581991d791181eafc0650de3b
codex        03514b1abc376a1987e8479e526c94639070119cd4110f08b9b2442e94c0656d
qwen-code    938a653c0971f8568161a2fd28fb7897e2a3ed39c58478a4ac9f084ff8ddbe61
kilo         c8952d184812089dc30cf2eb280bc16696282b250c630c2c1d83c63db288eadb
continue     bebe38e6c87f5155e50781291aebb69c8278ff39188af790c77b77f2eaa3afdc
cline        cfef6713de41569f434398133c33a938172e2993e697880c1544ebfa14606294
roo-code     cfef6713de41569f434398133c33a938172e2993e697880c1544ebfa14606294
goose        d5da8386e37191d87d63869146236fe62682e8e5dd8c6bf145e4adb94de8e471
openhands    33c0dcff81793b9d06327e4851e7f91ba81caa8f4e4132b2be2013b881f75953
```

The operator's output still carries the operator's resolved key where it
carried one, and it still carries the LAN-derived base URL
`http://192.168.182.132:11999/v1`, which is the behaviour the invariant
requires and the behaviour the member path deliberately does not have.

### The guard, proven non-vacuous

The guard was not merely green. Two deliberate perturbations were made and
reverted:

`%
text
baseline                                   4 passed
member path reaches for the LAN resolver  1 failed, 3 passed
the narrow context carries a resolved key  1 failed, 3 passed
restored                                   4 passed
`%

The first perturbation added a call to the integration resolver's LAN
fallback to the member's context builder, and the guard failed with
`member_snippet_context must not reach for resolve_advertised_base_url`.
The second added a resolved-key field to the narrow context, and the guard
failed with `the snippet context carries no resolved key`. Both
perturbations were reverted, and the working tree was confirmed clean
afterwards.

### Live member evidence

From an isolated operator-public instance, signed in as a member whose
profile is `allowed-members`: the client index carried eleven target links,
and each of the eleven target pages was opened and read. Every one of them
named the declared origin `http://127.0.0.1:11893/v1` as its only base
URL, and every one of them named the environment variable
`EGGPOOL_API_KEY` where a credential belongs:

`%
text
opencode     baseURL http://127.0.0.1:11893/v1   apiKey {env:EGGPOOL_API_KEY}
claude-code  base_url http://127.0.0.1:11893/v1   api_key EGGPOOL_API_KEY
aider        OPENAI_API_BASE=http://127.0.0.1:11893/v1  OPENAI_API_KEY=EGGPOOL_API_KEY
codex        base_url = "http://127.0.0.1:11893/v1"  env_key = "EGGPOOL_API_KEY"
qwen-code    base_url http://127.0.0.1:11893/v1   api_key EGGPOOL_API_KEY
kilo         apiBase http://127.0.0.1:11893/v1    apiKey EGGPOOL_API_KEY
continue     apiBase http://127.0.0.1:11893/v1    apiKey EGGPOOL_API_KEY
cline        openAiBaseUrl http://127.0.0.1:11893/v1  openAiApiKey EGGPOOL_API_KEY
roo-code     openAiBaseUrl http://127.0.0.1:11893/v1  openAiApiKey EGGPOOL_API_KEY
goose        GOOSE_PROVIDER__BASE_URL=http://127.0.0.1:11893/v1  GOOSE_PROVIDER__API_KEY=EGGPOOL_API_KEY
openhands    LLM_BASE_URL=http://127.0.0.1:11893/v1  LLM_API_KEY=EGGPOOL_API_KEY
`%

Each of the eleven pages was searched for a key-shaped string — a `sk-`
prefix, an `epk1_` credential, or a bearer value — and none carried one.
The Codex target's own page rendered a configuration that names no model
and says the client selects one itself, which is correct: the plan
requires a model only of the three targets that need one. A request made
with the member's own credential against the instance's declared origin
reached the instance, was served, and was recorded under the member's
identity. The pages were captured at 1440×900 and at 390×844, and neither
capture reported body overflow, duplicate element ids, or console
errors.

Not verified: the member path was not exercised against a second instance
that declares a different public origin, so the origin's effect on the
rendered base URL was observed on one instance only; the eleven member
snippets were not each compared byte-for-byte against their operator
counterparts, because the two paths differ by design in the credential and
the base URL; and the target that requires a model was not exercised on an
instance where the member has no authorized model, so that refusal is
argued from the code rather than seen.

## 5. Invariant review

- A member-facing configuration never contains a resolved secret.
  `rust/src/operations/integrations.rs:1012` refuses a resolved credential,
  and `rust/src/operations/integrations.rs:132` makes the two kinds of
  credential different types rather than different flags.
- The operator's command-line path is unchanged. It keeps resolving the
  operator's key, keeps its LAN-derived base URL, and keeps its lifecycle
  actions; section 4 shows all eleven rendered snippets are byte-identical
  before and after.
- The rendered base URL is the declared origin, not a LAN address.
  `rust/src/server/member_surface.rs:1151` reads `public_origin()` and the
  tooling guard fails if the member's path reaches for the integration
  resolver.
- The rendered model list is the member's own authorized models.
  `rust/src/server/member_surface.rs:1124` reads the same policy snapshot
  the request path enforces.
- The member surface stays server-rendered and script-free.
- The public surface's pixel design system stays code-owned. The client
  pages use the existing shell and the existing palette.
- A newly issued credential is shown once and never again. Nothing here
  reads or re-reads an issued credential.
- No configuration leaf, no migration, no stored state, and no new public
  path are added. The two new routes are member routes under
  `/my-account`, not public paths.

## 6. Failure and recovery review

- Duplicate delivery: not applicable. The page renders a configuration; it
  writes nothing and delivers nothing, so there is nothing to duplicate.
- Cancellation races: not applicable. The render is a bounded read of the
  policy snapshot.
- Restart: not applicable. The page holds no state of its own; the model
  list is read per request from the live snapshot.
- Partial persistence failure: not applicable. Nothing is persisted.
- Stale state: a snapshot that cannot be read is a refusal
  (`rust/src/server/member_surface.rs:1124`), never an empty model list,
  because an empty list would render a configuration that names no model
  the member may call.
- Contention and resource release: the render holds the runtime lease only
  for the duration of the policy read.
- Malformed input: the only caller-controlled input on the member's path
  is the target name in the URL, and an unknown target renders the
  not-found page rather than a default configuration.
- Unauthorised input: the member's models are the principal's own
  projection; a member cannot widen it.

## 7. Migration and compatibility review

No migration, no stored state, and no configuration leaf were added, so an
upgraded instance is unchanged apart from the two new member routes. The
schema chain stays at v86 for this milestone's purposes — v86 belongs to
M056 — and this milestone's own change set touches no migration.

The operator's command-line interface is unchanged in every respect: the
same subcommands, the same options, the same exit codes, and the same
rendered output, as section 4's byte-for-byte comparison shows. The
portable client-configuration crate's scope is unchanged; the narrow
context lives in EggPool's own operations module, beside the operator's
wider context.

The one compatibility limit is deliberate: a member's configuration names
the environment variable `EGGPOOL_API_KEY`, which is the variable the
instance's own managed setup already uses, so a member's harness and the
operator's tool agree on where the key lives.

## 8. Security review

- Authentication: both member routes sit behind the existing session gate
  (`rust/src/server/middleware.rs:353`), the same transport refusal, and
  the same origin rules as every other member route.
- Secret handling: the member context holds a reference to an environment
  variable, never a key, and the renderer refuses a resolved credential.
  The live page carried no key-shaped string.
- Disclosure: the page names the member's own models and the instance's
  declared origin. It names no provider, no upstream account, and no
  other member.
- Privilege bounds: the model list is the principal's own authorized
  projection from the policy snapshot the request path enforces; a model
  the member may not call never appears.
- Denial of service: the page renders a bounded number of snippets for a
  bounded model list, and it performs no outbound probe.
- Credential reuse: the operator's path keeps its resolved key, so the
  rendered operator output still carries a secret — which is why that path
  is operator-only and why the member path is a separate renderer input
  rather than a flag on the same one.

## 9. Documentation and operations

- `rust/src/public_site_docs.rs:205`: the clients topic now tells a member
  where the instance renders their configuration instead of telling them to
  run the operator's command.
- `CHANGELOG.md` records the member's own client configuration.
- `AGENTS.md` records the convention that a member-facing configuration
  carries an environment variable and never a resolved key, and that its
  base URL is the declared public origin rather than the integration
  resolver's LAN fallback.
- `architecture/overview.md` records the two new member routes.
- `docs/api-reference.md` records the member's client-configuration pages.
- Guards: `tests/tooling/test_member_client_configuration.py` pins the
  documentation topic, the absence of the LAN resolver on the member path,
  the absence of a resolved key in the narrow context, and the one
  spelling of the environment variable's name.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The member path was exercised on one instance and one declared origin | The origin's effect on the rendered base URL was observed once | A second instance with a different declared origin would close this |
| low | The refusal for a member with no authorized model was not seen rendered | The refusal is argued from the code | It follows from the same path that is already covered |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 055 is closed, and the next dependency may proceed. The
milestone's exit conditions are met, the operator's path is measurably
unchanged, and no public route, published figure, stored value, migration,
or configuration leaf was introduced. The deferred work the roadmap
records — a playground, a client installer, and a written configuration
into a member's machine — stays deferred.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M055 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/public-deployment/055-status.md`, and names the milestone in
the closed-milestone summary and in the public-deployment subsystem row;
`plans/subsystems/public-deployment-roadmap.md` moves row 55 from `ready` to
`closed` with the closure-record path; and
`plans/implementation/public-deployment/055-the-members-own-client-configuration.md`
moves its status from `ready` to `implemented`.
