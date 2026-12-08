# Public Deployment Milestone 041 — Benchmark scores

Status: blocked

Repository baseline: `aeafcb06`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-41--benchmark-scores`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 7 keeps benchmark scores out until they have a store, a boundary, or an external supply)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; decision 2 fixes what the public projection selects and how it groups)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (accepted; decision 5 selects nothing the projection does not already select — this milestone qualifies it)
- A new ADR (the next global number) is a hard dependency. It must decide whether a third party's score may be published on an unauthenticated surface, which source may be credited, whether the score is a claim or a measurement, the freshness statement a cached third-party figure needs, the attribution the source's terms require, and the rule that keeps a third party's claim beside this instance's own measurement without the two being read as the same kind of fact. Stop before implementation if the ADR is not accepted.
- The roadmap's deferred family may share one disclosure record: this plan states the decisions the disclosure family needs, and the first record accepted for that family is the one the sibling plans cite rather than opening a second one.

Primary class: capability

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` — the captured screenshots of `https://opencode.ai/data`. `ref_4.png` is the cache-ratio tail with the benchmarks section this milestone answers.
- `https://opencode.ai/data` — the live page the captures were taken from.

## 1. Objective

Publish, beside a model's own figures, the benchmark scores the instance
already collects for it — the evaluations a third party ran against that
model, credited to the party that ran them.

The instance already fetches them. The model-info layer reads external
catalogues, one of them is on by default, and the console already renders a
benchmark snapshot for an operator. What is missing is a decision: a third
party's claim about a model is not this instance's measurement, and putting
the two on one page invites a reader to read them as the same kind of fact.

## 2. Why this milestone is ready

Not ready at this baseline; the milestone is blocked on the disclosure ADR
named above. ADR-0017 decision 5 holds that the interaction publishes no
column the projection does not already select, and ADR-0029 decision 7 keeps
benchmark scores out until they have a boundary or an external supply.

The evidence below is why the plan is registered rather than handed off.

## 3. Current implementation evidence

- `rust/src/config.rs` — `ModelInfoSourcesConfig` names four sources: `provider_catalog` (priority 0), `openrouter` (enabled by default, priority 100, one-day cache), `artificial_analysis` (disabled by default, priority 50) and `huggingface` (disabled by default, priority 200, seven-day cache). The default is therefore one external source on and two off.
- `rust/src/config.rs` — `ModelInfoOverrideConfig.hide_benchmark_sources` is a per-model operator override that hides a model's benchmark sources.
- `rust/src/config.rs` — `model_info.sources.openrouter.enabled` is reload-classified, so enabling a source is a live configuration change.
- `rust/src/server/dashboard/render/models.rs` — the console already renders a benchmark snapshot for an operator, which is the shape the figure takes.
- `rust/assets/db/migrations/0036_model_info.sql` and `0038_model_info_phase5.sql` — the model-info store, which carries the fetched metadata and a nullable `family` label.
- `rust/src/public_stats.rs` — the public projection; its forbidden-column guard pins what the public SQL may select.
- `rust/src/db/repositories.rs` — the week and month projections, which read the aggregate store's traffic figures and know nothing about external catalogues.

## 4. Invariants that must not regress

- A third party's score is never presented as this instance's measurement, and the instance's own measured figures are never derived from, adjusted by, or averaged with a published score.
- A published score names the party that produced it, or the page states that it is unattributed; an unattributed number is not published as a benchmark.
- A published score never becomes a routing input, an admission input, a ranking input, or a pricing input.
- An operator's per-model override keeps its effect: a model whose benchmark sources are hidden publishes no score.
- No account, credential, cost, byte count, error text, request identity, or member reaches the page.
- No figure is presented without the window it belongs to; a score that is not a window's figure states its own age instead.
- The published model bound (25), the granularity (one day per bucket), the read budget, the cache, and the sixty-second cache lifetime are unchanged unless the ADR says otherwise.
- The surface stays unauthenticated, server-rendered and script-free, with its content security policy unchanged.
- No stored state, no configuration leaf, and no migration unless the ADR requires the score to be published from a snapshot rather than a live fetch.

## 5. Scope

### In scope

- The benchmark figure for a published model, in the sources the ADR admits.
- The attribution, the freshness statement, and the definition of what a
  score is.
- The projection that reads the score the instance already fetches, without
  fetching on the public read path.
- The figure's label and its one-sentence definition.
- The documentation that states the sources, the attribution, and the
  override.

### Explicitly out of scope

- The routing, discovery, pricing, and admission paths that already consume
  the model-info layer; they are unchanged.
- Market share by provider or by model author, cost per session, geography,
  unique users and weekly retention, per-model pages, the thirty-day
  percentile, and the caller-chosen period, which are separate deferred
  facts.
- The console's benchmark snapshot, which is operator-facing and unchanged.
- The published models, their windows, and their traffic figures.

## 6. Required production changes

**The source.** The instance fetches benchmark metadata through the
model-info sources, and the ADR decides which of them may be published. A
source that is off by default stays off until an operator turns it on; the
public surface publishes what the instance has, and says when it has
nothing.

**The fetch.** The public read path must not fetch. A score is published
from what the model-info layer already holds, or the ADR requires a
snapshot of it. A live fetch on a public request would put a third party's
latency and availability inside the page's own budget and the per-peer read
budget, which is the page's most expensive mistake.

**The attribution and the freshness.** Every published score names the party
that produced it and states its age, because a score is a claim about a
model at a moment, and a model changes. The age comes from the model's
cached metadata, not from a new request.

**The separation.** The score is presented in its own panel, never inside
the window's figures, and the page states that it is a third party's
evaluation rather than a measurement of this instance's traffic. A reader
must not be able to read a score as this instance's observation.

**The operator's override.** `hide_benchmark_sources` keeps its effect: a
model whose benchmark sources the operator hid publishes no score, and the
page does not publish a placeholder that reads as a missing measurement.

**The projection.** The new query reads the model-info store, which is not
the aggregate store the other panels read, so the read budget and the cache
account for it. It selects no provider, account, cost, byte count, error
text, request identity, or member.

## 7. Ordered work packages

### Work package A — The disclosure ADR (hard dependency)

Intent: settle whether a third party's score may be published, and how it is
credited.

Required changes: write and accept the ADR, qualifying ADR-0029 decision 7
and ADR-0017 decision 5; record the rejected options, including the one
that publishes a score without attribution and the one that fetches on the
public read path.

Acceptance evidence: an accepted ADR referenced from this plan and from the
roadmap.

### Work package B — The figure and its attribution

Intent: publish a score with its source, its age, and its definition.

Required changes: the panel in the statistics renderer; the attribution; the
freshness statement; the one-sentence definition in
`render_stats_methodology`; the copy that states it is a third party's
evaluation.

Acceptance evidence: the served markup carries the score, its attribution,
its age, and its definition, and names no other figure's window.

### Work package C — The read path

Intent: publish what the instance holds without fetching on the request.

Required changes: the read from the model-info store; the cache and the
read-budget accounting for it; the empty state for a model with no score and
for a model whose operator hid its sources.

Acceptance evidence: an integration target proves a score is published for a
fixture with metadata, and that no outbound request is made while serving
the page.

### Work package D — The guards and the documentation

Intent: keep the separation and the boundary visible.

Required changes: extend the forbidden-column guard if the new query reaches
a column it must not; state the sources, the attribution, and the override
in the API reference; keep the model's own traffic figures derived only from
the aggregate store.

Acceptance evidence: each guard passes against the implementation and is
shown failing against a deliberate violation.

## 8. Failure, cancellation, restart, contention semantics

The figure is a read over the model-info store. A failed read leaves the
panel absent and the failed-read degradation unchanged; the rest of the page
keeps its figures. A model with no cached metadata publishes the empty
state, not a placeholder score and not an error.

Nothing is fetched on the public read path, so a third party's outage
changes nothing about the page's cost. The cached metadata's own lifetime
and refresh belong to the model-info layer and are unchanged.

## 9. Compatibility and migration

An instance upgrading publishes the score under the ADR's rule; the figures
it already publishes are unchanged. No migration is required, because the
metadata is already stored, unless the ADR requires a snapshot of it, in
which case that is one additive migration with a checksum entry.

An instance with the external sources off publishes no score, and the page
says so rather than showing an empty panel that reads as a missing
measurement.

The crate is not published as a library API and the only consumer is this
repository, so a change to the published statistics types is not a public
compatibility event.

## 10. Required tests

- Unit — the score's attribution resolution; the age computed from the
  cached metadata; the empty state.
- Integration — `rust/tests/public_site_stats_leaderboard.rs` proves the
  score is published with its attribution, its age, and its definition, and
  that it is not presented inside the window's figures.
- Negative — a model whose operator hid its benchmark sources publishes no
  score; a model with no metadata publishes the empty state.
- Guard — the forbidden-column guard still fails a projection that selects
  an account, a cost, or a request identity.
- Compatibility — the existing fixed-window targets pass unchanged, and the
  model-info targets pass unchanged.

All Rust targets run serial (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Plus the narrowest focused target for the change:
`cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1`.

## 12. Documentation updates

- `docs/api-reference.md` — the statistics section states the benchmark
  figure, its attribution, its freshness, and the operator's override.
- `CHANGELOG.md` under Changed — the statistics page publishes benchmark
  scores, if the ADR admits them.
- The public-deployment roadmap's milestone 41 body and its status row.
- The registry's plan tables, its Public deployment row, and a paragraph
  recording the milestone's activation and closure.

## 13. Acceptance criteria

- The page publishes a benchmark score for a model, labelled with its
  source, its age, and its definition.
- A published score is never presented as this instance's measurement, and
  the instance's own traffic figures are unchanged by it.
- A model whose operator hid its benchmark sources publishes no score, and a
  model with no metadata publishes the empty state.
- Serving the page makes no outbound request.
- No account, credential, cost, byte count, error text, request identity, or
  member reaches the page.
- No stored state, no configuration leaf, and no migration unless the ADR
  required one.

## 14. Stop conditions

Stop and report rather than improvise when: the ADR is not accepted; the
score can only be published by fetching on the public read path; the source's
terms do not permit republication; the score would be published without an
attribution; or the work would let a published score influence routing,
pricing, or admission.

## 15. Closure evidence required

- The accepted ADR and the decisions it qualifies.
- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for the score, its attribution, and its age,
  captured live against a rebuilt instance.
- The evidence that serving the page made no outbound request.

## 16. Handoff notes

- The ADR is the gate. The question is not whether the instance has the
  scores — it does — but whether a third party's claim about a model belongs
  beside this instance's measurements of that model.
- Do not fetch on the public read path. The page's read budget and its
  latency are the instance's own, and a third party's availability should
  not be inside them.
- The sibling disclosure plans (M036 to M040, and M042 to M043) share this
  decision family; once one record is accepted, they cite it rather than
  opening another.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
