# Public Deployment Milestone 058 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/058-the-member-client-configuration-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-58--the-members-client-configuration-corrected`

Repository baseline reviewed: `6dfad915` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `6a4c49e1` — the implementation commit for M058: it carried the shared
  base-URL root derivation, the five production sites that now route through
  it, the member's encoded model chooser, the escaped-once model note, the
  unit and integration tests, the tooling guard, this closure record, the
  roadmap rows, the registry rows, and the documentation. The change set was
  created from `6dfad915` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked capture
  tree and `mock.pid` are development artefacts and are not part of the
  change set.

## 1. Executive finding

Milestone 058 is closed. Two defects sat in the member's own client
configuration, and neither was visible in a shipped rendering: the member's
context derived its base-URL root by a different rule from the operator's four
other sites, and the member's model chooser built a query value with HTML
escaping alone.

The first is now one derivation. `derive_base_url_root` states what a
base-URL root is — the base URL without its `/v1` suffix — and every site
that carries a root routes through it, the member's included, applied to the
member's own normalised base URL. On an instance whose declared public origin
carries a path prefix, the member's root is now the root above the prefix,
which is the value the operator's path has always produced for the same base
URL.

The second is now an encoded query value. The chooser carries the chosen
model percent-encoded, with the encoder the module already held and the
request log's own next-page link already used, and the server's own extractor
decodes it back to the identifier it came from.

A third defect surfaced while the milestone was being implemented and was
closed with it. The model note was escaped by the chooser and then escaped
again by the section that carries it, so a model whose identifier holds `&`
rendered as `model-a&amp;b`. The note is now named once and escaped once,
and the live capture shows the page naming the model the member chose.

Nothing an operator or a member can read changed except that. The operator's
eleven rendered configurations are byte-identical to what they were once the
`opencode` renderer's own wall-clock warning timestamp is normalised out,
measured against the baseline binary; the member's eleven configurations name
the same origin, the same models, and the same environment variable; and the
member's routes, the stored values, the migrations, and the published figures
are untouched.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Every context that carries a base-URL root derives it through one shared rule | rust/src/operations/integrations.rs:178 | pass | `derive_base_url_root` is the one derivation; the four operator sites and the member's site all call it. |
| The operator's contexts produce the roots they produced before | rust/src/operations/integrations.rs:3038 | pass | The local context still pairs `http://192.168.1.100:11300/v1` with `http://192.168.1.100:11300`, the remote context still strips the `/v1` suffix from the advertised base URL, and the host override keeps its pair. |
| The member's context derives its root from its own normalised base URL | rust/src/operations/integrations.rs:2973 | pass | A bare origin, a trailing-slash origin, and a `/prefix/v1` origin each yield the shared derivation applied to the member's own base URL. |
| A declared origin of `https://gateway.example/prefix/v1` yields the root `https://gateway.example/prefix` | rust/src/operations/integrations.rs:2973 | pass | The member's context for that origin carries exactly that root. |
| The member and the operator agree on the root for the same base URL | rust/src/operations/integrations.rs:3021 | pass | The two paths agree for a bare origin, a `/v1` origin, and a `/prefix/v1` origin. |
| The member's chooser writes an encoded query value | rust/src/server/member_surface.rs:1057 | pass | The live chooser carried `?model=acme-large` and `?model=model-a%26b`. |
| The encoded value decodes back to the model it names | rust/src/server/member_surface.rs:1983 | pass | The server's own query extractor decoded the encoded identifier back to it, for `&`, `+`, `#`, `%`, a space, and a non-ASCII character. |
| A model whose identifier holds a reserved character renders that model | rust/tests/public_member_surface.rs:1062 | pass | The resolved page named `This configuration names the model model-a&amp;b.` and never `model-a&amp;amp;b`. |
| The operator's eleven rendered configurations are byte-identical to what they were, apart from the `opencode` renderer's own wall-clock warning timestamp | rust/src/operations/integrations.rs:231 | pass | The baseline binary and the implementation binary rendered all eleven against the same configuration; once that timestamp is normalised out, their digests match one for one. |
| The member's eleven rendered configurations are unchanged by the milestone | rust/src/server/member_surface.rs:1274 | pass | The live index rendered eleven configurations naming the declared origin's API root and `EGGPOOL_API_KEY`, and no LAN address and no resolved credential. |
| The member surface stays server-rendered and script-free | rust/src/server/member_surface.rs:286 | pass | The live index and the live target page carried no script element. |
| The member's context builder is the only production site that changed | rust/src/operations/integrations.rs:1006 | pass | No route, stored value, migration, configuration leaf, or public page was added. |

## 3. Production implementation evidence

- The shared derivation: `rust/src/operations/integrations.rs:178` declares
  `derive_base_url_root`, whose own documentation states what a base-URL
  root is and that every context that carries one derives it there. A base
  URL that does not carry the `/v1` suffix is its own root, so exactly one
  suffix is stripped and `https://gateway.example/v1/v1` yields
  `https://gateway.example/v1`.
- The operator's four sites: `rust/src/operations/integrations.rs:383`
  (`build_endpoint_context_with_credential`),
  `rust/src/operations/integrations.rs:450` (`build_context`),
  `rust/src/operations/integrations.rs:606`
  (`build_remote_context_from_config`), and
  `rust/src/operations/integrations.rs:949` and
  `rust/src/operations/integrations.rs:958` (`apply_overrides`, for the
  base-URL override and the host override) all call the one derivation.
- The member's site: `rust/src/operations/integrations.rs:1015`
  (`member_snippet_context`) derives the member's root by applying the same
  function to the member's own normalised base URL, where the base URL comes
  from the configuration's own normaliser
  (`rust/src/config.rs:2033`, `normalize_advertise_base_url`), which
  preserves a `…/v1` path including a reverse-proxy prefix.
- The operator's conversion: `rust/src/operations/integrations.rs:231`
  still converts the operator's wider context into the narrow one field for
  field, and the narrow context still carries both a base URL and a
  base-URL root (`rust/src/operations/integrations.rs:165`).
- The chooser: `rust/src/server/member_surface.rs:1057`
  (`client_target_body`) writes the chosen model into the query string
  with the module's own percent-encoder
  (`rust/src/server/member_surface.rs:1816`, `urlencode`), while the
  link's text keeps its HTML escaping. The encoder's output is unreserved
  characters, `+`, and `%XX`, none of which need HTML escaping.
- The escaped-once note: the same function names the chosen model in the
  note, and the section that carries the note
  (`rust/src/server/member_surface.rs:286`, `section`) escapes it once.
  The pre-existing double escape is gone.
- The query's own reader: `rust/src/server/member_surface.rs:1114`
  (`ClientTargetQuery`) is the target page's only caller-controlled input,
  and `rust/src/server/member_surface.rs:1274` (`client_target_page`)
  filters the decoded model against the member's own authorized list before
  anything renders.
- The tests: `rust/src/operations/integrations.rs:2953`,
  `rust/src/operations/integrations.rs:2973`,
  `rust/src/operations/integrations.rs:3021`, and
  `rust/src/operations/integrations.rs:3038` cover the shared derivation,
  the member's root, the two paths' agreement, and the operator's unchanged
  roots; `rust/src/server/member_surface.rs:1966` and
  `rust/src/server/member_surface.rs:1983` cover the encoding and the
  round trip through the server's own extractor.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o005 -- --test-threads=1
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

### The operator's rendered output, before and after

The operator's eleven snippets were rendered twice: once by the binary built
at the baseline commit `6dfad915` and once by the binary built from this
change set, each against the same isolated configuration and its own fresh
database, with `--no-clipboard --print-secret` and, for the one target that
delivers to the clipboard, the clipboard read back.

The `opencode` renderer writes a warning line onto stdout when the catalogue
cannot be read, and that line carries a wall-clock timestamp. The timestamp
was normalised out before digesting, so the digest compares the rendered
configuration rather than the moment it was rendered. With that
normalisation, all eleven outputs are byte-identical and their SHA-256
digests match one for one:

```text
claude-code  cb03fd80a878f50d01d96536d755ed949f54fc18b17a68c5e10df24fbd59cabf
opencode    d390737f713797256fd06c7d0115199a4b6fc8dc2f29d2dbce8a40788327792e
aider       ddb3f18eb3ba080398d1851f50b218cca3d538296b8bfa566f053fc0213425d9
codex       72b8ac244b2aeded9696aa4b44bad270ab46066efb5946b5eba78648156f2139
qwen-code   56a21376ff115c19294aa31554497561110a83540c014ba4b317bb59b8e28a35
kilo        ed2e955cc5e3a519def75556a07fc426f0a6d281bf9eeec7ce640f2883b5e034
continue    1d73aed7bf7a1e7b6ce943aec63d475c664cd3588ae92bfbe316857df5d3f39a
cline       daf4a85dac7c260d0eea299bd399dbe0744559cc204c4f00da2f4e5958d38968
roo-code    daf4a85dac7c260d0eea299bd399dbe0744559cc204c4f00da2f4e5958d38968
goose       6a81cb2799bf29712f0f3ce29e9d74859c0bf20fb3dfe5f0d1ce9686ad95fc9b
openhands   d5f336be4895d3dca3b50945bf2ceb871cffbfe0cc5e667aa879c6d517e4d948
```

The operator's output still carries the operator's resolved key where it
carried one, and it still carries the LAN-derived base URL
`http://192.168.182.132:11981/v1`, which is the behaviour the invariant
requires and the behaviour the member path deliberately does not have.

### Live member evidence

From an isolated operator-public instance whose declared public origin
carries a path prefix — `http://127.0.0.1:11971/prefix/v1`, whose root is
`http://127.0.0.1:11971/prefix` — signed in as a member whose profile is
`allowed-members` and whose own catalogue holds two models, one of them
`model-a&b`:

- The client index rendered eleven configurations. Every one of them named
  the declared origin's normalised API root
  `http://127.0.0.1:11971/prefix/v1` and the environment variable
  `EGGPOOL_API_KEY`, and none of them named a LAN address or a
  key-shaped string.
- The pages carried no script element.
- The per-target page for `codex` carried the chooser, and the chooser's
  links were `/my-account/clients/codex?model=acme-large` and
  `/my-account/clients/codex?model=model-a%26b`. Neither link carried a raw
  reserved character in its query.
- Following the encoded link resolved to the page that names the chosen
  model: `This configuration names the model model-a&amp;b.`, escaped
  exactly once, never `model-a&amp;amp;b`.

### The member's root, measured

Against the shared derivation, the member's context yields:

| Declared origin | Member's base URL | Member's base-URL root |
|---|---|---|
| `https://gateway.example` | `https://gateway.example/v1` | `https://gateway.example` |
| `https://gateway.example/v1/` | `https://gateway.example/v1` | `https://gateway.example` |
| `https://gateway.example/v1` | `https://gateway.example/v1` | `https://gateway.example` |
| `https://gateway.example/prefix/v1` | `https://gateway.example/prefix/v1` | `https://gateway.example/prefix` |

The shared derivation itself strips exactly one `/v1` suffix, so
`https://gateway.example/v1/v1` yields `https://gateway.example/v1` and a
base URL that carries no `/v1` suffix is its own root.

### The M055 closure's open finding

The M055 closure record left one low finding open: the member path was
exercised on one instance and one declared origin. It is closed by this
milestone's second instance, whose declared public origin carries a path
prefix, and by the live capture above.

### The guard, proven non-vacuous

The guard was not merely green. Two deliberate perturbations were made and
reverted, and the restoration of each file was asserted:

```text
CAUGHT  the member path derives its root by trimming slashes
    FAILED tests/tooling/test_member_client_configuration.py::test_member_snippet_context_uses_shared_base_url_root_derivation
CAUGHT  the chooser writes an unencoded query value
    FAILED tests/tooling/test_member_client_configuration.py::test_member_model_chooser_urlencodes_its_query_value
2 of 2 perturbations were caught
```

The first perturbation replaced the member context's own derivation with the
old trailing-slash trim, and the guard failed with `the member snippet
context must use derive_base_url_root`. The second replaced the chooser's
encoded query value with the raw model, and the guard failed with `the
member model chooser must URL-encode its model query value`. Both
perturbations were reverted, and each reverted file was confirmed byte for
byte identical to its state before the perturbation.

### What was not verified

The base-URL root a context carries is still read by no renderer, so the
corrected derivation is not observable in a rendered page; it is proved by
the unit tests and by the two paths' agreement, not by a page.

The member path was exercised on one instance whose declared origin carries
a prefix, and on one member; a second origin with a different prefix, and a
second member, were not exercised.

The operator's eleven snippets were compared on one configuration, and the
member's eleven configurations were not each compared byte for byte against
their operator counterparts, because the two paths differ by design in the
credential and the base URL.

The target that requires a model was not exercised on an instance where the
member has no authorized model.

## 5. Invariant review

- Every context that carries a base-URL root derives it through one rule.
  `rust/src/operations/integrations.rs:178` is that rule, and the five
  production sites that carry a root call it.
- The operator's command-line path is unchanged. It keeps resolving the
  operator's key, keeps its LAN-derived base URL, and keeps its lifecycle
  actions; section 4 shows all eleven rendered configurations are
  byte-identical before and after once the renderer's own wall-clock warning
  timestamp is normalised out.
- The rendered base URL is the declared origin, not a LAN address. The
  member's context still reads `public_origin()`, and the live capture
  shows no LAN address in any of the eleven configurations.
- A member-facing configuration never contains a resolved secret. The
  member context still holds the name of an environment variable, and the
  live capture found no `sk-` prefix, no `epk1_` credential, and no
  bearer value.
- Every model named in a rendered configuration is one the member may call.
  The chooser links into the member's own authorized projection, and the
  page still filters the decoded model against that projection before it
  renders.
- The member surface stays server-rendered and script-free.
- The public surface's pixel design system stays code-owned. No colour,
  font, or raised element was added.
- No configuration leaf, no migration, no stored state, and no new public
  path are added.

## 6. Failure and recovery review

- Duplicate delivery: not applicable. The page renders a configuration; it
  writes nothing, so there is nothing to duplicate.
- Cancellation races: not applicable. The render is a bounded read of the
  policy snapshot.
- Restart: not applicable. The page holds no state of its own.
- Partial persistence failure: not applicable. Nothing is persisted.
- Stale state: a snapshot that cannot be read is still a refusal, never an
  empty model list.
- Contention and resource release: unchanged. The render holds the runtime
  lease only for the duration of the policy read.
- Malformed input: the target page's only caller-controlled input is the
  model. The encoded value decodes to the identifier it encoded, so a member
  cannot smuggle a second parameter through the model value, and an
  identifier that decodes to nothing the member may call renders the page
  without a chosen model, as it does today.
- Unauthorised input: the member's models are the principal's own authorized
  projection, and the encoding changes no authority.

## 7. Migration and compatibility review

No migration, no stored state, and no configuration leaf. The schema chain
is unchanged.

No rendered configuration changes for a member whose origin is a bare
origin, and none for the operator. Three behaviours change, and none is
visible in a shipped rendering before the change:

- The base-URL root a context carries is derived by the shared rule. The
  member's root for a prefix-bearing declared origin changes from the API
  root to the root above the prefix, which is the value the operator's path
  has always produced for the same base URL. The field is unread by any
  renderer today, so no output depends on it.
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

## 8. Security review

- Authentication: the member's routes sit behind the existing session gate,
  the existing transport refusal, and the existing origin rules. Nothing in
  this milestone changes that.
- Secret handling: the member context holds a reference to an environment
  variable, never a key. The live page carried no key-shaped string.
- Disclosure: the page names the member's own models and the instance's
  declared origin. It names no provider, no upstream account, and no other
  member.
- Privilege bounds: the model list is the principal's own authorized
  projection from the policy snapshot the request path enforces.
- Denial of service: the page renders a bounded number of snippets for a
  bounded model list, and it performs no outbound probe. The encoding
  lengthens a link by a bounded amount.
- Injection: the query value is percent-encoded rather than HTML-escaped,
  so a reserved character in a model identifier cannot end the parameter
  early, and the link's text keeps its HTML escaping so a reserved character
  cannot inject markup.
- Audit: the milestone adds no write, so it adds no audit row.

## 9. Documentation and operations

- `rust/src/operations/integrations.rs:178`: the shared derivation's own
  documentation states what a base-URL root is and that every context that
  carries one uses it.
- `docs/api-reference.md`: the member's client-configuration section states
  that the rendered base URL is the declared origin normalised to the API
  root and that a model in the chooser is carried as an encoded query value.
- `AGENTS.md`: the convention that every context carrying a base-URL root
  derives it through one rule, and that the member's chooser encodes its
  query value.
- `CHANGELOG.md`: an entry naming the corrected root derivation and the
  encoded chooser.
- `plans/implementation/public-deployment/058-the-member-client-configuration-corrective.md`:
  the third finding, the double-escaped model note, is recorded in the
  plan's own evidence, scope, and design sections.
- Guards: `tests/tooling/test_member_client_configuration.py` pins the
  shared derivation on the member's path and the encoded chooser, and
  `tests/tooling/test_closure_record_citations.py` now covers milestones 35
  through 59, so this record's own citations and vocabulary are checked by it.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The base-URL root a context carries is still read by no renderer | The corrected derivation is proved by the unit tests and by the two paths' agreement, not by a rendered value | A milestone that renders the root can read it safely; the rule is now one derivation |
| low | The operator's `opencode` renderer writes a warning line carrying a wall-clock timestamp onto stdout | The rendered configuration cannot be compared byte for byte without normalising that timestamp | The warning belongs on stderr; a later milestone may move it, and the normalisation is stated in this record |

| low | The repository's tooling files do not satisfy the installed ruff's format and line-length rules, and the four files that do not are unchanged by this milestone | The two lint commands report four files and four errors, and the same report appears at the baseline commit | A separate change may reformat those four files against the installed ruff; this milestone's own tooling file is clean |
No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 058 is closed, and the next dependency may proceed. The
milestone's exit conditions are met: the root is one derivation on every
path that carries one, the chooser's query value is encoded and decodes back
to the model it names, the operator's eleven rendered configurations are
byte-identical apart from the renderer's own wall-clock warning timestamp, and
no route, published figure, stored value, migration, or configuration leaf was
introduced. The deferred work the roadmap records — a
playground, a client installer, and a written configuration into a member's
machine — stays deferred.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M058 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/public-deployment/058-status.md`, and names the milestone in
the closed-milestone summary and in the public-deployment subsystem row;
`plans/subsystems/public-deployment-roadmap.md` moves row 58 from `ready` to
`closed` with the closure-record path; and
`plans/implementation/public-deployment/058-the-member-client-configuration-corrective.md`
moves its status from `ready` to `implemented`.
