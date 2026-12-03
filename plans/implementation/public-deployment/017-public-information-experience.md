# Public Deployment Milestone 017 — The public information experience

Status: implemented

Repository baseline: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus the uncommitted M012/M014/M015/M016 change set

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#5-target-architecture`
- `plans/subsystems/public-deployment-roadmap.md#7-milestones`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13–14)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` (accepted)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (unchanged; its fixed window and eight-page vocabulary stay in force)
- `plans/adrs/ADR-0018-public-front-door-for-operator-public-instances.md` (unchanged)

Primary class: capability

## 1. Objective

Give an operator-public instance a public information surface a visitor can
actually use: a documentation section that explains how to call the instance,
a statistics page that shows the shape of the 24-hour window and states its
own freshness, and a visual refresh that makes the public site read as a
product surface rather than a default page.

## 2. Why this milestone is ready

Hard dependency M005 (public site surface) is closed, M015 (console-editable
public site and public stats) is closed, and M016 (the public front door) is
closed. ADR-0019 is accepted. M015 and M016 are soft dependencies: this
milestone builds on their surfaces but neither blocks nor is blocked by them.

## 3. Current implementation evidence

- `rust/src/server/public_site.rs` renders the eight public pages and the
  front door. `site_landing`, `site_stats`, `site_pricing`, and
  `informational_page` share one `render_shell`.
- `rust/src/public_site.rs` holds `SITE_CSS`, the embedded stylesheet, and
  the branding snapshot resolution.
- `rust/src/public_site_content.rs` holds the stored override half of the
  site: the fixed eight-slug `PAGE_SLUGS` vocabulary and the bounded field
  grammar.
- `rust/src/public_stats.rs` holds the cached projection, the single-flight
  cache, and the per-IP read budget.
- `rust/src/db/repositories.rs` holds `PUBLIC_STATS_TOTALS_SQL` and
  `PUBLIC_STATS_MODELS_SQL`, both over the fixed `-24 hours` window.
- `rust/src/server/middleware.rs` holds `is_public_site_path`, the
  profile-aware predicate, and `is_public_front_door`, the separate
  profile-aware apex gate.
- `rust/src/server/mod.rs` mounts the public routes inside the
  operator-public branch and the apex on mutually exclusive branches.
- `tests/tooling/test_public_site_surface.py`,
  `tests/tooling/test_registration_surface.py`, and
  `tests/tooling/test_public_stats_disclosure.py` guard the surface, the
  route set, and the disclosure boundary.
- `rust/tests/public_site.rs` holds the HTTP-level public surface tests.

Known gaps at baseline: the public site has no documentation route; the
statistics page renders no chart and no freshness line; the stylesheet is a
single flat rule set; and the public HTML response carries the console's
content security policy, which does not forbid script by default.

## 4. Invariants that must not regress

- `local` mounts no public route, reads no public site row, and answers an
  anonymous root with the sign-in handoff exactly as before.
- The public site stays out of `is_unconditionally_public`.
- The public early return in `authenticate` stays before the access-state
  read, and the front door stays a separate profile-aware gate.
- The statistics window stays fixed at 24 hours, and no request can widen it
  or select a period.
- The statistics projection selects no provider id, account name, cost,
  byte count, error string, or request identity, and groups by model id
  alone.
- Public statistics stay off until an operator turns them on, stay cached,
  and stay bounded by the per-IP read budget.
- The stored page vocabulary stays exactly the eight slugs, and the console
  editor keeps its grammar.
- The public surface stores no secret, prompt, raw body, or payment data.

## 5. Scope

### In scope

- A code-owned public documentation section: an index and six topics.
- A fixed-window hourly statistics series, rendered as a server-generated
  inline SVG chart, with a summary sentence and a freshness line.
- A token-driven visual refresh of the public stylesheet and shell.
- A public-only content security policy that forbids script by default.
- Rust HTTP-level tests, tooling guards, and documentation updates.

### Explicitly out of scope

- A caller-selected statistics period and any chart beyond the fixed window.
- Extending the stored page vocabulary, a migration, a configuration leaf,
  or any stored state.
- Operator-editable documentation.
- Restyling the console or the signup flow's own layout.
- A public model catalogue, a public health indicator, or a public status
  feed.

## 6. Required production changes

**Storage and migrations.** None. The documentation content is compiled into
the binary in a new module `rust/src/public_site_docs.rs`. The migration
count stays at 79 and no checksum or runtime-manifest entry changes.

**Protocol and DTOs.** None. The new routes are HTML pages. The public
statistics projection gains one aggregate.

**Runtime and concurrency.** The new series aggregate runs inside the
existing public-stats cache refresh, so it inherits the single-flight
refresh, the 60-second TTL, and the per-IP read budget. No new writer, no
new lock, and no second SQLite gate.

**Operator surface.** The console editor is unchanged. The operator's own
copy stays in the stored overrides.

**Security and auth.** The documentation routes are mounted in the
operator-public branch and listed exactly in `is_public_site_path`. Public
HTML responses carry their own content security policy with
`default-src 'none'`.

**Docs and guards.** New tooling guards for the documentation routes and the
series projection; updates to the registration non-registration set, the
route topology, `docs/api-reference.md`, `docs/deployment.md`,
`architecture/overview.md`, `AGENTS.md`, and `CHANGELOG.md`.

## 7. Ordered work packages

### Work package A — The code-owned documentation module

Intent: give the public site a reference surface that ships with the runtime.

Required changes: add `rust/src/public_site_docs.rs` with a fixed topic
vocabulary, the block grammar, the index copy, and the topic and path
lookups, plus in-module unit tests.

Acceptance evidence: the module compiles, the unit tests pass, and every
topic carries a title, a summary, and at least one section.

### Work package B — The documentation routes and their gates

Intent: serve the documentation under the same three gates as the rest of
the public site.

Required changes: add the index and topic handlers in
`rust/src/server/public_site.rs`; mount the seven routes in the
operator-public branch of `rust/src/server/mod.rs`; add the seven exact
literals to `is_public_site_path`; document them in the route-topology
paragraph.

Acceptance evidence: each topic renders unauthenticated under an
operator-public profile; a closed profile serves none of them; the
registration-surface guard's non-registration set lists the new paths.

### Work package C — The fixed-window statistics series

Intent: show the shape of the window without widening it.

Required changes: add `PUBLIC_STATS_SERIES_SQL` in
`rust/src/db/repositories.rs` over the same fixed window, grouped by hour
and model id; add the series types and the repository read in
`rust/src/public_stats.rs`; carry the series in the cached projection.

Acceptance evidence: the series aggregate uses `datetime('now', '-24 hours')`
and accepts no parameter; the disclosure guard covers the new constant; the
projection returns one point per hour that has traffic.

### Work package D — The chart, the summary, and the freshness line

Intent: turn the statistics page into a picture a reader can read.

Required changes: render the series as an inline SVG stacked column chart
with a legend and an hour axis; add the summary sentence and the freshness
line to the statistics page.

Acceptance evidence: the page contains one SVG chart whose column count
equals the number of hours with traffic; the page states the window length
and the generation time.

### Work package E — The visual refresh

Intent: make the public site read as a product surface.

Required changes: rewrite `SITE_CSS` as a token-driven stylesheet; give the
landing page a hero and a card grid; give a documentation topic a sidebar;
refresh the metric grid, the tables, and the footer.

Acceptance evidence: the stylesheet defines the tokens the pages use; the
landing page renders the hero and the grid; a topic page renders the
sidebar; every page still renders without an external resource reference.

### Work package F — The public content security policy

Intent: make the no-script property enforced rather than conventional.

Required changes: add a public HTML response helper with
`default-src 'none'`, an inline-style allowance, and a self image source;
use it for every public page including the signup flow.

Acceptance evidence: a public page's response header forbids script by
default; the signup pages still render and still post to self.

### Work package G — Tests, guards, and documentation

Intent: make the change auditable.

Required changes: extend `rust/tests/public_site.rs` with the
documentation, chart, freshness, and policy assertions; add a tooling guard
for the documentation surface; extend the disclosure guard to the series
constant; update the registration non-registration set; update the operator
and architecture documentation.

Acceptance evidence: the full Rust workspace suite and the full tooling suite
pass, and the release-document validator passes.

## 8. Failure, cancellation, restart, contention semantics

The documentation routes are pure reads of compiled content and the generation
snapshot, so they have no partial-failure state: an unavailable generation
answers the same unavailable page the other public pages answer.

The series aggregate runs inside the existing cache refresh. A failed series
read degrades the chart, not the page: the page renders its summary and
tables and omits the chart, and the failure is logged without a figure. A
failed refresh leaves the previous cache entry in place, exactly as it does
today for the totals.

There is no new writer, no new lock, and no cancellation boundary. The
per-IP read budget is unchanged, so a flood is denied at capacity rather than
displacing a live bucket.

## 9. Compatibility and migration

Backward compatible. No migration, no configuration change, and no stored
state. The new routes are additive and appear only under an operator-public
profile. `/v1/models`, the inference endpoints, and the console are
unchanged. The public pages keep their existing paths, content sources, and
status codes.

## 10. Required tests

- `rust/tests/public_site.rs`: the documentation index and every topic
  render unauthenticated under an operator-public profile; a closed profile
  serves none of them; the statistics page carries the chart, the summary,
  and the freshness line; the public response forbids script by default.
- `rust/tests/public_site.rs`: the existing statistics assertions continue
  to hold, including the `__deprecated__` exclusion and the fixed window.
- `tests/tooling/test_public_information_surface.py` (new): the
  documentation vocabulary is fixed and code-owned; the routes are exact
  literals in the profile-aware predicate; the public pages carry no script
  element and no external resource reference.
- `tests/tooling/test_public_stats_disclosure.py` (extended): the series
  constant uses the fixed window, accepts no parameter, and selects no
  forbidden column.
- `tests/tooling/test_registration_surface.py` (extended): the
  non-registration set lists the documentation paths.
- `tests/tooling/test_public_site_surface.py`: unchanged and still passing;
  the stored vocabulary is still exactly eight slugs.

All Rust tests run serial (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
uv sync --locked
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

Plus the narrowest focused target for the change. The closure record must
state which commands were run and their results.

## 12. Documentation updates

- `docs/api-reference.md`: the new public documentation routes and the
  public page policy.
- `docs/deployment.md`: the public site's documentation section and the
  stricter public response policy.
- `architecture/overview.md`: the route-topology paragraph gains the
  documentation routes.
- `architecture/deep-dive-on-prem-user-access.md`: the public surface
  section records the code-owned documentation boundary.
- `AGENTS.md`: the public-surface conventions gain the documentation
  section and the public content security policy.
- `CHANGELOG.md`: an Unreleased entry.

## 13. Acceptance criteria

1. An anonymous visitor at `/site/docs` under an operator-public profile
   receives the documentation index listing exactly the six topics.
2. An anonymous visitor at each topic path receives that topic, rendered with
   its sections, lists, code blocks, and fact tables.
3. A closed profile serves none of the documentation paths and mounts no
   public route.
4. The statistics page renders a summary sentence, a freshness line naming
   the window and the generation time, an SVG chart with one column per hour
   that has traffic, and the per-model table.
5. The series aggregate uses the same fixed 24-hour window, accepts no
   caller-supplied parameter, and selects no forbidden column.
6. No public page contains a script element or an external resource
   reference, and the public response policy forbids script by default.
7. The stored page vocabulary remains exactly eight slugs.
8. A `local` instance is behaviourally identical to the baseline.

## 14. Stop conditions

Stop and report rather than improvise when: the fixed window would have to
widen or become caller-selected; the documentation would have to become
stored or operator-editable; a migration or a configuration leaf would be
required; the public page would need script or a third-party asset; the
stored page vocabulary would have to change; the `local` profile would
change; or the work would move into another subsystem.

## 15. Closure evidence required

The closure record must contain: the requirement-to-evidence matrix for
ADR-0019's ten decisions; the exact verification commands and their results;
the live-instance observation of every documentation page, the statistics
page, and the closed-profile refusal; the `local` counter-check; a
statement that no migration, configuration leaf, or stored state was added;
and any unresolved finding with a severity tag.

## 16. Handoff notes

Rust tests are serial. The build lock is held by the parent session, so a
worker must not run cargo. `artifacts/` stays untracked. The working tree
already holds the uncommitted M012/M014/M015/M016 change set; preserve it and
do not commit or push.
