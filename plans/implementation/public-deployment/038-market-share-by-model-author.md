# Public Deployment Milestone 038 — Market share by model author

Status: blocked

Repository baseline: `aeafcb06`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-38--market-share-by-model-author`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 7 keeps market share by model author out until it has a store, a boundary, or an external supply)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; decision 2 fixes the public projection's grouping and forbids the provider, account, and cost columns)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (accepted; decision 5 groups by model alone and selects no provider id — this milestone qualifies it)
- A new ADR (the next global number) is a hard dependency. It must decide where the model-to-author mapping comes from and who owns it, what counts as an author, whether an author may be named on the public surface, how an unmapped model is presented, and whether the mapping is operator-stored, operator-configured, or a bundled curated asset. Stop before implementation if the ADR is not accepted.
- The roadmap's deferred family may share one disclosure record: this plan states the decisions the disclosure family needs, and the first record accepted for that family is the one the sibling plans cite rather than opening a second one.

Primary class: capability

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` — the captured screenshots of `https://opencode.ai/data`. `ref_4.png` is the cache-ratio tail with the market-share section this milestone answers for the author dimension.
- `https://opencode.ai/data` — the live page the captures were taken from.

## 1. Objective

Publish which authors' models carried the traffic, as a share of the window —
the figure a reader uses to judge an ecosystem rather than a single model.

The obstacle is not the share. It is that the instance does not know who
authored a model. It knows the provider that served it, the catalogue it
discovered it in, and a family label a catalogue chose — none of which is an
authorship fact.

## 2. Why this milestone is ready

Not ready at this baseline; the milestone is blocked on the disclosure ADR
named above. The ADR decides where the mapping comes from, which is an
architecture decision with three real answers and no obvious winner: a bundled
curated asset, an operator-configured map, or an operator-stored table.

The evidence below is why the plan is registered rather than handed off.

## 3. Current implementation evidence

- `rust/assets/db/migrations/0001_initial.sql` — the `models` table carries `model_id`, `display_name`, `protocol`, `capabilities`, `source_metadata`, `first_seen_at`, `last_seen_at`, `protocol_source`, `endpoint_path`, `resolution_status` and `provider_id`. It has no author column.
- `rust/assets/db/migrations/0036_model_info.sql` and `0038_model_info_phase5.sql` — the model-info store adds a nullable `family TEXT` column. A family is a catalogue's grouping label, not a statement of authorship.
- `rust/src/config.rs` — `ModelInfoOverrideConfig.family` is an operator's label for a model, so an operator can already say something about a model that is not the model's author.
- `rust/src/public_stats.rs` — the public projection; its forbidden-column guard pins the columns the public SQL may not select.
- `rust/src/db/repositories.rs` — the week and month projections group by model alone, which is where an author grouping would be introduced.
- `rust/src/public_site_content.rs` — the existing provider-free rate projection, which shows the shape of a projection that publishes a market fact without naming an account.

## 4. Invariants that must not regress

- No account, credential, cost, byte count, error text, request identity, or member reaches the page.
- The mapping's authority is single: a model has one author, and the page never shows two answers for the same model.
- A model with no mapping is presented as unmapped, never assigned to an author by inference, prefix matching, or a default.
- No figure is presented without the window it belongs to, and the page never sums across windows.
- The published model bound (25), the granularity (one day per bucket), the read budget, the cache, and the sixty-second cache lifetime are unchanged unless the ADR says otherwise.
- The surface stays unauthenticated, server-rendered and script-free, with its content security policy unchanged.
- The provider-free projections stay provider-free; an author share does not become a provider share by the back door.
- No stored state and no configuration leaf unless the ADR chooses one.

## 5. Scope

### In scope

- The model-to-author mapping the ADR chooses, and where it lives.
- The author share for a published window, computed over the same
  aggregates the week and month projections read.
- The presentation of an unmapped model.
- The share's figure, its label, and its one-sentence definition.
- The documentation that states the mapping's authority and its staleness.

### Explicitly out of scope

- Market share by provider, which is a separate deferred fact with its own
  disclosure decision.
- The per-account, per-credential, and per-cost dimensions, which stay out.
- The remaining deferred facts: unique users and weekly retention, cost per
  session, geography, benchmark scores, per-model pages, the thirty-day
  percentile, and the caller-chosen period.
- The published models, their windows, and their figures.

## 6. Required production changes

**The mapping.** The ADR decides between three shapes, and each has a cost
the implementer must not choose unilaterally:

- A bundled curated asset in the repository, like the provider profile asset
  `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml`.
  It is reviewable and secret-free, but it goes stale against the model
  catalogue and the instance cannot correct it.
- An operator-configured map. It is current and it is the operator's, but it
  adds a configuration leaf, and therefore a reload-policy row and a restart
  requirement.
- An operator-stored table, like the public site's stored overrides. It is
  live and editable, but it adds storage, an audit path, and a second store
  beside the catalogue.

**The projection.** The author share reads the same aggregate buckets the
week and month projections read, groups them by the author the mapping
resolves, and computes each author's share of the window's traffic. The
mapping is applied in the query or in the projection, never in the store, so
a corrected mapping re-shapes the published figures without a migration.

**The unmapped bucket.** Models with no mapping are aggregated into one
published row, or excluded and named in the caption, as the ADR decides. A
model is never assigned an author by inference.

**The mapping's freshness.** A curated or stored mapping is a fact about
models that change. The page states the mapping's authority and, if the ADR
requires it, the mapping's age, so a reader knows how current the authorship
claim is.

**The panel.** The figure is a panel beside the existing ones, with the
window's label, its own source statement, and its own one-sentence
definition. It is markup and stylesheet rules; the surface stays
script-free.

## 7. Ordered work packages

### Work package A — The mapping ADR (hard dependency)

Intent: settle where the mapping lives and who owns it.

Required changes: write and accept the ADR, qualifying ADR-0029 decision 7
and ADR-0017 decision 5; record the three mapping shapes with their costs
and the rejected one; decide the disclosure of an author name.

Acceptance evidence: an accepted ADR referenced from this plan and from the
roadmap.

### Work package B — The mapping

Intent: one authority for a model's author, with a stated lifecycle.

Required changes: the mapping in the shape the ADR chose, with its review or
edit path; the resolution that a model has exactly one author; the
staleness statement.

Acceptance evidence: a fixture proves a mapped model resolves to its author,
an unmapped model resolves to the unmapped bucket, and no model resolves to
two authors.

### Work package C — The projection

Intent: publish the share from the aggregates the page already reads.

Required changes: the author grouping over the published window; the share
computation; the model bound and the granularity unchanged; the mapping
applied outside the store.

Acceptance evidence: a unit test proves the shares sum to the window's
total, with the unmapped bucket included.

### Work package D — The panel and the definition

Intent: publish the share with its window, its authority, and its
definition.

Required changes: the panel in the statistics renderer; the label; the
one-sentence definition in `render_stats_methodology`; the copy that states
the mapping's authority.

Acceptance evidence: the served markup carries the share, its label, its
definition, and the unmapped treatment.

### Work package E — The guards and the documentation

Intent: keep the boundary and the mapping's authority visible.

Required changes: extend the forbidden-column guard if the mapping's shape
adds a column to a query; state the mapping's authority in the API
reference; keep the mapping reviewable (a bundled asset) or editable (a
stored table) as the ADR chose.

Acceptance evidence: each guard passes against the implementation and is
shown failing against a deliberate violation.

## 8. Failure, cancellation, restart, contention semantics

The share is a read over the same buckets as the existing projections. A
failed read leaves the panel absent and the failed-read degradation
unchanged. A mapping that cannot be read is not a partial figure: it is a
failed read, and the panel says so rather than publishing a share computed
from half a mapping.

A bundled mapping is read at startup; a stored mapping is read per request
within the existing bounded read. Neither is written by the public read
path, so there is no partial state to reconcile.

## 9. Compatibility and migration

An instance upgrading publishes the author share under the ADR's rule; the
figures it already publishes are unchanged. If the ADR chooses a stored
mapping, that is one additive migration with a checksum entry; no existing
migration is edited, and an instance with an empty mapping publishes the
unmapped bucket rather than an empty share that reads as no traffic.

The crate is not published as a library API and the only consumer is this
repository, so a change to the published statistics types is not a public
compatibility event.

## 10. Required tests

- Unit — a model resolves to one author; an unmapped model resolves to the
  unmapped bucket; the shares sum to the window's total.
- Integration — `rust/tests/public_site_stats_leaderboard.rs` proves the
  share is published with its window, its definition, and its mapping
  authority.
- Negative — a mapping that resolves one model to two authors fails the
  resolution rather than publishing one of them.
- Guard — the forbidden-column guard still fails a projection that selects
  an account, a cost, or a request identity.
- Compatibility — the existing fixed-window targets pass unchanged.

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

- `docs/api-reference.md` — the statistics section states the author share,
  the mapping's authority, and the unmapped treatment.
- `CHANGELOG.md` under Changed — the statistics page publishes an author
  share, if the ADR admits one.
- The public-deployment roadmap's milestone 38 body and its status row.
- The registry's plan tables, its Public deployment row, and a paragraph
  recording the milestone's activation and closure.

## 13. Acceptance criteria

- The page publishes an author share for a published window, labelled with
  that window and defined in one sentence.
- The shares sum to the window's total, and unmapped models are presented as
  unmapped rather than assigned.
- A model resolves to exactly one author, and a model with no mapping is
  never assigned by inference.
- The mapping's authority is stated on the page.
- No account, credential, cost, byte count, error text, request identity, or
  member reaches the page, and the provider-free projections stay
  provider-free.
- No stored state and no configuration leaf unless the ADR chose one.

## 14. Stop conditions

Stop and report rather than improvise when: the ADR is not accepted; the
mapping can only be built by inferring an author from a model name or a
provider; the mapping's shape would require editing an immutable migration or
adding a configuration leaf without a reload-policy row; or the work would
publish an author outside the public statistics page.

## 15. Closure evidence required

- The accepted ADR and the decisions it qualifies.
- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for the share and for the unmapped treatment,
  captured live against a rebuilt instance.
- The evidence that the mapping has a single authority and a stated
  lifecycle.

## 16. Handoff notes

- The ADR is the gate. The interesting decision is not the share, it is
  where the mapping lives: a bundled asset goes stale, an operator map
  costs a configuration leaf and a restart, a stored table costs storage and
  an audit path.
- Do not infer an author. A model whose author is unknown is unmapped, and
  the page says so.
- The sibling disclosure plans (M036, M037, and M039 to M041) share this
  decision family; once one record is accepted, they cite it rather than
  opening another.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
