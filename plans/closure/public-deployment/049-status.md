# Public Deployment Milestone 049 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/049-the-model-directory-and-its-pages.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-49--the-model-directory-and-its-pages`

Repository baseline reviewed: `526bc67d` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `1e201b7b` — the implementation commit for the M047 to M053 line: it
  carried the model directory, a page for every published model, the navigation entry, and the sitemap bounded by the offering, together with the other six milestones of the line, this
  closure record, the roadmap rows, the registry rows, and the
  documentation. The change set was created from `526bc67d` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked
  `artifacts/` tree and `mock.pid` are development artefacts and are not
  part of the change set.

## 1. Executive finding

Milestone 049 is closed. The public site now serves a model directory at
`/site/models` and a page of its own for every published model, and both are
derived from the operator's declared offering intersected with the models the
instance can serve. The trailing-week leaderboard no longer decides which
model has a page.

A published model that carried no traffic still has a page, and that page
says so: the window states that the model carried no traffic in it rather
than publishing zeroes. An identifier the operator did not publish receives
the same uniform not-found response as any other unknown path and is never
reflected into the page.

The directory is not gated by the statistics switch. The operator's switch
governs the traffic figures, not which models the instance publishes, so a
directory renders with its models and states that the instance does not
publish its traffic figures when the switch is off.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The directory is one exact public path | rust/src/server/mod.rs:1591; rust/src/server/middleware.rs:397 | pass | The path is an exact literal in the public-path predicate and it stays out of the profile-blind list. |
| The directory lists the published models in the operator's order | rust/src/server/public_site.rs:303,2446 | pass | The handler resolves the published set and renders the models in the stored order with a compact fact line. |
| Every published model has a page, including one with no traffic | rust/src/server/public_site.rs:341,2308 | pass | The page renders the fact sheet and states the absence of traffic in each window instead of showing zeroes. |
| An unpublished identifier is refused uniformly and never reflected | rust/src/server/public_site.rs:341 | pass | The identifier is resolved against the published set and the handler answers with the uniform not-found response. |
| The fact sheet renders with its classes | rust/src/server/public_site.rs:2352 | pass | The renderer prints every fact's class and its one-sentence meaning. |
| The navigation gains one directory entry | rust/src/server/public_site.rs:1392,1427 | pass | The entry is derived from the mounted family and appears in the one-row navigation. |
| The sitemap lists the directory and exactly the published pages | rust/src/server/public_site.rs:1051 | pass | The sitemap is derived from the stored slugs, the topic vocabulary, and the offering's bound, so it cannot advertise a page the instance would not serve. |
| The leaderboard no longer decides page eligibility | rust/src/server/public_site.rs:303,341 | pass | The leaderboard projection was retired from the public surface and the eligibility reads the offering. |
| The full verification matrix passes with and without default features | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, and the tooling suite all pass. |

## 3. Production implementation evidence

`rust/src/server/public_site.rs:303` adds the directory handler, and
`rust/src/server/public_site.rs:341` adds the per-model handler. Both resolve
against the published set the offering projection returns, and neither reads
the catalogue, the discovery projection, or the leaderboard for eligibility.
The per-model handler answers with the uniform not-found response for an
identifier outside the published set and never reflects the identifier into
the response.

The renderers follow: `rust/src/server/public_site.rs:2446` renders the
directory, `rust/src/server/public_site.rs:2308` renders one model's page,
and `rust/src/server/public_site.rs:2352` renders the fact strip. The
statistics figures are optional on both pages, so an instance whose operator
switch is off states that it does not publish its traffic figures and still
publishes the models.

The page assembles its fact sheet and its benchmark panel from one set of
rows: the adapter passes the model's own benchmark rows at
`rust/src/server/public_site.rs:761` and the panel reads the same group at
`rust/src/server/public_site.rs:2372`. A model whose sources the operator
hid publishes no score and the panel says so, rather than showing a zero.

The routes are mounted in `rust/src/server/mod.rs:1591` to `1593`, and the
public-path predicate in `rust/src/server/middleware.rs:397` names the
directory exactly while the dynamic per-model path is decided by the bounded
segment rule at `rust/src/server/middleware.rs:450`.

The mount point is one named constant, `MODEL_DIRECTORY_PATH` at
`rust/src/server/public_site.rs:54`, which the sitemap, the navigation, and
the per-model path builder all read, so the route and the advertised entry
cannot drift apart.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_model_pages -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

### Results

Executed in this session: formatting, default and no-default strict Clippy,
the no-default-features check, Ruff format and check, and Pyright all passed.
The serial Rust workspace suite reported 1833 passed and 0 failed across 121
test binaries, and the tooling suite reported 478 passed and 1 skipped.

The focused target `public_site_models` reported 9 passed and 0 failed, and
`public_site_model_pages` reported 1 passed and 0 failed. The latter is the
milestone 42 segment-rule and canonical test, retargeted from the
leaderboard to the offering: the same bounded one-segment rule, the same
declared-origin canonical, and the same non-reflecting answer for an
identifier the instance does not publish.

### Live verification

The three pages were captured from a running instance under an operator-public
profile with a declared offering, and the captures were read at a desktop
width. The directory lists the declared models in the operator's order, a
model page carries its fact strip and its windows, and the comparison page
carries its two selects. The captures are not retained because `artifacts/`
is a development artefact.

The first pass of that visual review found two presentation defects and both
were fixed and re-captured: the fact sheet's benchmark row contradicted the
benchmark panel beneath it, and the compared models' benchmark rows could
not be told apart. A third, a row-header label broken mid-word by the shared
stylesheet's word-breaking rule, was fixed in the stylesheet at
`rust/src/public_site.rs:239` and the other public pages were re-captured
to confirm the change did not move them.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| Page eligibility comes from the offering, never from the catalogue or the traffic | rust/src/server/public_site.rs:303,341 |
| A published model with no traffic still has a page | rust/src/server/public_site.rs:2308 |
| An unpublished identifier receives the uniform non-reflecting answer | rust/src/server/public_site.rs:341 |
| The directory path is an exact literal behind the operator-public gate | rust/src/server/middleware.rs:397 |
| The per-model path carries exactly one bounded segment | rust/src/server/middleware.rs:450 |
| The canonical is built from the declared origin and never from a request header | rust/src/server/public_site.rs:2894 |
| The navigation and the sitemap derive from the published set | rust/src/server/public_site.rs:1051,1392 |
| The surface stays server-rendered, script-free, and under its own content security policy | rust/src/server/public_site.rs:2446 |
| The read budget and the cached period read are unchanged | rust/src/server/public_site.rs:303 |
| The page's fact sheet and its benchmark panel read the same rows | rust/src/server/public_site.rs:761,2372 |

## 6. Failure and recovery review

A failed offering read, a failed fact list, or a failed statistics
projection renders the surface's unavailable note rather than an empty
directory that would read as "nothing is offered". An empty published set
renders the directory with its empty state, which is a different outcome from
a failure.

An unpublished identifier is refused before any store is read for it, so a
guess costs nothing and cannot be used to probe the catalogue. The identifier
never reaches the page, the canonical, or the log.

A published model with no statistics row renders its windows with the
absence stated, so a new model that has never served a request is described
honestly from its first day.

## 7. Migration and compatibility review

No migration, no configuration leaf, and no change to the request path. The
pages read the offering table that milestone 047 added, so an instance that
upgrades serves an empty directory until the operator declares a model. The
public route family keeps milestone 42's bounded one-segment rule, so a
published model keeps its page at the same path.

The statistics switch keeps its old meaning: it governs the traffic figures.
The pages no longer depend on it for eligibility, and an instance whose
operator switch is off publishes its models and states that it withholds its
figures.

## 8. Security review

The public pages stay unauthenticated and behind the operator-public profile
gate, and the dynamic path stays behind the exact predicate rather than the
profile-blind list. The pages are server-rendered, carry no script, no
third-party asset, and no web font, and they run under the surface's own
content security policy.

A visitor-supplied identifier is resolved against a bounded published set and
is never reflected, never used as a store key, and never used to build a
query. The canonical comes from the operator's declared origin, so a request
header cannot become an advertised address.

The read budget still answers `429` at capacity, so the directory cannot be
used to amplify the instance's read cost.

## 9. Documentation and operations

`docs/deployment.md` states the directory, the page family, the publication
rule, the empty states, and the upgrade step. `docs/api-reference.md` lists
the new public route. `CHANGELOG.md` records the directory and the page
family. `AGENTS.md` records that the directory is derived from the offering
projection and that a published model without traffic still has a page.

The tooling guards keep the route family honest: `tests/tooling/test_public_model_pages.py`
reads the public surface and the middleware, and
`tests/tooling/test_registration_surface.py` keeps the registration census
aware of the new public paths.

No operator recovery action is required.

## 10. Unresolved findings

Nothing remains outstanding for M049.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | At the review baseline, a model page existed only for a model in the trailing-week leaderboard, so an operator could not describe a newly offered model before its first request, and an internally routed model that happened to carry traffic could not be kept out of the public site. | The public page family was a by-product of traffic rather than of the operator's choice. | Resolved by this milestone: the directory and its pages are derived from the offering projection, and a published model with no traffic still has a page. |
| low | The closure visual verification found that the shared stylesheet's word-breaking rule let a row-header label break inside a word, so the fact sheet's benchmark label was published as *BENCHMARK* and *S* on two lines. | A published fact label was unreadable on a narrow column. | Resolved during closure: a row header keeps its word, and the other public pages were re-captured to confirm nothing else moved. |

## 11. Roadmap disposition

Milestone 049 closes. The directory and the page for every published model
landed, the leaderboard no longer decides eligibility, and the navigation and
the sitemap follow the offering. Roadmap row 49 reads `closed`, and the
implementation plan status is `implemented`.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; five rows in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M051; the most-recently-closed summary line, which
  now names this milestone; and a dated registration paragraph.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 49's row in the
  milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/049-the-model-directory-and-its-pages.md`:
  the plan, whose status is `implemented`.
