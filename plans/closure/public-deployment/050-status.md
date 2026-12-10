# Public Deployment Milestone 050 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/050-a-comparison-the-visitor-may-choose.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-50--a-comparison-the-visitor-may-choose`

Repository baseline reviewed: `526bc67d` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `1e201b7b` — the implementation commit for the M047 to M053 line: it
  carried the two bounded selects over the published vocabulary, the server-selected default pair, and the unfiltered canonical, together with the other six milestones of the line, this
  closure record, the roadmap rows, the registry rows, and the
  documentation. The change set was created from `526bc67d` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked
  `artifacts/` tree and `mock.pid` are development artefacts and are not
  part of the change set.

## 1. Executive finding

Milestone 050 is closed. The comparison page now lets the visitor choose the
pair. It carries two bounded selects over the published vocabulary, the
default pair is the first two published models in the operator's order, and a
pair naming a model the instance does not publish falls back to that default
without being reflected into the page.

The comparison's only caller-controlled input is that bounded pair. The
canonical stays the unfiltered path, so a selected pair never becomes a
separately indexed address, and the page keeps the shape ADR-0031
established for the statistics period: a native form, a closed vocabulary, a
server-side resolution, and a script-free surface.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The visitor chooses the pair | rust/src/server/public_site.rs:2732 | pass | Two native selects over the published models, submitted as a GET form with no other state. |
| The default pair is deterministic | rust/src/server/public_site.rs:922 | pass | The default is the first two published models in the operator's order. |
| The vocabulary is the published set, not the catalogue | rust/src/server/public_site.rs:407,922 | pass | The resolution reads the published set and refuses a pair outside it. |
| An unknown or duplicate pair falls back and is never reflected | rust/src/server/public_site.rs:922 | pass | The handler resolves the requested pair, falls back when it is not usable, and never echoes the supplied value. |
| The canonical is the unfiltered path | rust/src/server/public_site.rs:2894 | pass | The canonical is the comparison path itself, built from the declared origin and never from a request header. |
| The pair is not a path segment | rust/src/server/public_site.rs:407 | pass | The handler reads the query and takes no path extractor, so the pair cannot widen the route family. |
| The surface stays script-free | rust/src/server/public_site.rs:2732 | pass | The control is native markup and the page loads nothing. |
| The full verification matrix passes with and without default features | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, and the tooling suite all pass. |

## 3. Production implementation evidence

`rust/src/server/public_site.rs:407` is the comparison handler. It reads the
request URI, asks the resolution for a pair, and renders the comparison. It
takes no path extractor, so the visitor's choice cannot become a route
segment and cannot widen the public path family.

`rust/src/server/public_site.rs:922` is the resolution. It takes the
published identifiers and the requested pair, and it returns the chosen pair:
the requested pair when both identifiers are published and distinct, and the
first two published models otherwise. It never returns a value the instance
does not publish, so a guess cannot be reflected.

`rust/src/server/public_site.rs:2732` renders the control, with the options
built from the published models in the operator's order, and
`rust/src/server/public_site.rs:2685` renders the comparison itself. The
canonical is produced by the surface's own response builder, so the
comparison's canonical is the unfiltered path under the declared origin.

The comparison reads its benchmark rows once, grouped by model, and hands
each model its own rows to its fact column. The benchmark panel at
`rust/src/server/public_site.rs:2401` prints the model beside every row,
because the two compared models may publish the same benchmark and a row
without its model would be unreadable.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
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

The focused target `public_site_models` reported 9 passed and 0 failed,
including the comparison's default pair, a requested published pair, a
requested unpublished pair that falls back, and the canonical's origin.

### Live verification

The comparison page was captured from a running instance under an
operator-public profile with a declared offering of more than one model. The
two selects list the published models, the default pair is rendered, and the
canonical is the unfiltered comparison path. The captures are not retained
because `artifacts/` is a development artefact.

The visual review of that capture found that the compared models' benchmark
rows were merged into one table without naming their model, so two rows
carrying the same benchmark could not be told apart. The panel was corrected
and the page was captured again.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| The pair is the page's only caller-controlled input | rust/src/server/public_site.rs:407 |
| The vocabulary is the published set | rust/src/server/public_site.rs:922 |
| The default pair is the first two published models | rust/src/server/public_site.rs:922 |
| The canonical is the unfiltered path under the declared origin | rust/src/server/public_site.rs:2894 |
| The route family keeps its bounded one-segment rule | rust/src/server/middleware.rs:450 |
| The surface stays server-rendered, script-free, and under its own content security policy | rust/src/server/public_site.rs:2732 |
| No new store, no new cache, and no new configuration leaf | rust/src/server/public_site.rs:407 |
| The published statistics figures and their disclosure rules are unchanged | rust/src/server/public_site.rs:2685 |
| Every compared benchmark row names the model it belongs to | rust/src/server/public_site.rs:2401 |

## 6. Failure and recovery review

A pair that names an unpublished model, repeats a model, or names no model at
all falls back to the default pair rather than failing. The page therefore
answers for every request, including a hand-edited query string, and a
malformed pair cannot produce an error page for a visitor.

The requested value is never reflected: the handler renders the pair the
resolution returned, not the pair the request named, so a probe cannot learn
whether a model exists from the page.

The published set is read once per request, so a larger offering does not
multiply the page's reads, and the read budget still answers `429` at
capacity.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, and no change to the
request path. The comparison route keeps the path milestone 42 published, so
an existing link keeps working and now offers the visitor a choice. The
public route family, its three gates, its declared origin, and its content
security policy are unchanged.

## 8. Security review

The page stays unauthenticated and behind the operator-public profile gate.
The only caller-controlled input is the bounded pair, it is resolved against
the published set, and it is never reflected, never used as a store key, and
never used to build a query.

The canonical comes from the operator's declared origin, so a request header
cannot become an advertised address, and a selected pair cannot become a
separately indexed URL. The page loads no script and no third-party asset,
and it runs under the surface's own content security policy.

## 9. Documentation and operations

`docs/deployment.md` states the two selects, the default pair, the canonical
rule, and that the pair is drawn from the published set.
`docs/api-reference.md` describes the comparison route and its bounded
input. `CHANGELOG.md` records the visitor-selected pair. `AGENTS.md` records
that the comparison's only caller-controlled input is the bounded pair drawn
from the published vocabulary, with the canonical at the unfiltered path.

The tooling guard `tests/tooling/test_public_model_pages.py` reads the
handler, the resolution, and the control, and fails against a reflected
identifier, a pair resolved outside the published set, a canonical built from
a request header, and a scripted control.

No operator recovery action is required.

## 10. Unresolved findings

Nothing remains outstanding for M050.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | At the review baseline, the comparison chose the two busiest published models on the server's own, so a reader could not compare the two models they cared about, and the choice was not stated anywhere. | The comparison answered a question the reader did not ask. | Resolved by this milestone: the visitor chooses the pair from two bounded selects, the default is deterministic, and the canonical stays the unfiltered path. |
| low | The closure visual verification found that the benchmark panel merged the two models' rows into one table without naming their model, so two rows carrying the same benchmark name could not be told apart. | A reader could attribute a score to the wrong model. | Resolved during closure: every compared row carries its model, and `rust/tests/public_site_models.rs` pins it. |

## 11. Roadmap disposition

Milestone 050 closes. The visitor may choose the pair from the published
vocabulary, the default pair is deterministic, and the canonical is the
unfiltered path. Roadmap row 50 reads `closed`, and the implementation plan
status is `implemented`.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; five rows in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M051; the most-recently-closed summary line, which
  now names this milestone; and a dated registration paragraph.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 50's row in the
  milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/050-a-comparison-the-visitor-may-choose.md`:
  the plan, whose status is `implemented`.
