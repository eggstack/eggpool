# Public Deployment Milestone 037 — Market share by provider

Status: implemented

Repository baseline: `585a089f`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-37--market-share-by-provider`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; decision 2 sums the provider dimension away on purpose and forbids `provider_id` in the week projection — this milestone qualifies it)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 7 keeps market share by provider out until it has a store, a boundary, or an external supply)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (accepted; decision 5 groups by model alone and selects no provider id — this milestone qualifies it)
- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` (accepted; it decides whether a provider may be named, which provider dimension may be published, what the share is measured over, and the disclosure rule that keeps a share from re-identifying an account or a single upstream)
- `plans/adrs/ADR-0035-the-provider-share-window-and-the-open-ended-quantile.md` (accepted; it qualifies ADR-0032 decision 3 by reading that decision's window list as the aggregate-backed periods of ADR-0031's vocabulary - `2d`, `7d`, `14d`, and `30d` - so a request-backed period publishes no provider share, while the share's measure, its derivation, and its disclosure rule are unchanged)
- ADR-0032 is the accepted record for the deferred disclosure family, so this plan and its siblings cite one record rather than opening a second one.

Primary class: capability

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` — the captured screenshots of `https://opencode.ai/data`. `ref_4.png` is the cache-ratio tail with the market-share section this milestone answers for the provider dimension.
- `https://opencode.ai/data` — the live page the captures were taken from.

## 1. Objective

Publish which providers carried the traffic behind the published models, as a
share of the window.

The instance knows this. The aggregate store keys on the provider for every
bucket it writes, so the share is one grouping away. The only thing standing
in the way is a decision: naming a provider on an unauthenticated page is a
disclosure, and the public projection sums that dimension away on purpose.

## 2. Why this milestone is ready

Not ready at this baseline; the milestone is blocked on the disclosure ADR
named above. ADR-0024 decision 2 forbids `provider_id` in the public week
projection, ADR-0017 decision 5 keeps the projection grouped by model alone,
and ADR-0029 decision 7 keeps market share out. Nothing here needs a new
store.

The evidence below is why the plan is registered rather than handed off.

## 3. Current implementation evidence

- `rust/assets/db/migrations/0032_usage_rollups.sql` — the aggregate store's primary key includes `provider_id`, so the provider dimension is present in every bucket it writes.
- `rust/src/public_stats.rs` — the unit tests pin the forbidden-column list, which names `provider_id`, `account_id`, `account_name`, the cost columns, the byte columns, the error columns, and the request-identity columns; the week and month projections are held to that list.
- `rust/src/db/repositories.rs` — the week and month projections group by model alone and sum the provider, account, protocol and status dimensions away, which is what ADR-0024 decision 2 decided.
- `rust/src/public_site.rs` — the public page vocabulary; the stored page set stays at eight slugs and the surface stays script-free.
- `rust/src/server/public_site.rs` — the statistics renderer; a market-share figure would be a new panel beside the existing ones.
- `rust/src/public_site_content.rs` — the plan listing and rates projections, which already publish a provider-free rate projection and mark an upper bound when providers disagree.

## 4. Invariants that must not regress

- No account, credential, cost, byte count, error text, request identity, or member reaches the page, whatever the ADR decides about providers.
- A provider share never names an account, and never reveals which account serves a provider.
- No figure is presented without the window it belongs to, and the page never sums across windows.
- The published model bound (25), the granularity (one day per bucket), the read budget, the cache, and the sixty-second cache lifetime are unchanged unless the ADR says otherwise.
- The surface stays unauthenticated, server-rendered and script-free, with its content security policy unchanged.
- A provider share is a share of the window, never a rank of models, and it never replaces the per-model rows.
- No stored state, no configuration leaf, and no migration unless the ADR requires an aggregate.

## 5. Scope

### In scope

- The provider share for a published window, in the dimension and over the
  measure the ADR decides.
- The projection that reads the provider dimension the aggregate store
  already keeps.
- The share's figure, its label, and its one-sentence definition in the
  methodology block.
- The copy that states what the share is measured over.

### Explicitly out of scope

- The per-account, per-credential, and per-cost dimensions, which stay out
  whatever the ADR decides.
- Market share by model author, which is a separate deferred fact with its
  own mapping to build.
- The remaining deferred facts: unique users and weekly retention, cost per
  session, geography, benchmark scores, per-model pages, the thirty-day
  percentile, and the caller-chosen period.
- The published models, their windows, and their figures.

## 6. Required production changes

**The projection.** A new query groups the aggregate store by provider over
the published window and computes each provider's share of the window's
traffic. The provider dimension is already in the store's key, so the read
is an indexed aggregate over the same buckets the week and month projections
already read.

**The disclosed dimension.** Whether the published figure is a share of
requests, a share of tokens, or the provider that served the most traffic is
the ADR's decision. It is not the implementer's, because the three disclose
different things: a share of tokens names the provider that carries the
instance's cost, and a share of requests names the provider that carries the
instance's traffic.

**The disclosure rule.** A share that would reveal a single upstream's
presence, or a provider serving one model on one account, is either
withheld or aggregated by the ADR's rule. The rule is part of the ADR
because a share of one is a naming.

**The panel.** The figure is a panel beside the existing ones, with the
window's label, its own source statement, and its own one-sentence
definition. It is a table or a list of markup and stylesheet rules; the
surface stays script-free, so there is no chart library.

**The forbidden-column guard.** The guard that pins the public SQL's
forbidden-column list is revised against the ADR: `provider_id` becomes an
allowed column for the share query and stays forbidden everywhere else. The
guard must still fail a projection that reaches an account, a cost, a byte
count, an error text, or a request identity.

## 7. Ordered work packages

### Work package A — The disclosure ADR (hard dependency)

Intent: settle whether a provider may be named, and what a name discloses.

Required changes: write and accept the ADR, qualifying ADR-0024 decision 2,
ADR-0017 decision 5, and ADR-0029 decision 7; record the rejected options,
including the one that publishes the provider per model and the one that
publishes a provider's account count.

Acceptance evidence: an accepted ADR referenced from this plan and from the
roadmap.

### Work package B — The projection

Intent: read the provider dimension the store already keeps, over the same
indexes and the same bounds.

Required changes: the provider grouping query over the published window; the
share computation; the model bound and the granularity unchanged; the
provider-free queries unchanged.

Acceptance evidence: a unit test proves the shares sum to the window's total
for a fixture, and that the query is an indexed aggregate over the existing
buckets.

### Work package C — The panel and the definition

Intent: publish the share with its window, its measure, and its definition.

Required changes: the panel in the statistics renderer; the label; the
one-sentence definition in `render_stats_methodology`; the copy that states
what the share is measured over.

Acceptance evidence: the served markup carries the share, its label, and its
definition, with the surface still script-free.

### Work package D — The guards and the documentation

Intent: keep the boundary visible to the next agent.

Required changes: revise the forbidden-column guard against the ADR so the
provider column is allowed in the share query and forbidden elsewhere; state
the figure in the API reference.

Acceptance evidence: each guard passes against the implementation and is
shown failing against a deliberate violation.

## 8. Failure, cancellation, restart, contention semantics

The share is a read. A failed read leaves the panel absent and the
failed-read degradation unchanged; the rest of the page keeps its figures. A
share withheld by the ADR's rule is a published decision and is rendered as
such, not as an error and not as zero.

The read is one more indexed aggregate over the aggregate store, so it costs
the same class of work as the week and month reads. The per-peer read budget
and the single-flight cache account for it; nothing is written and nothing
needs a restart.

## 9. Compatibility and migration

An instance upgrading publishes the share under the ADR's rule; the figures
it already publishes are unchanged, and the provider-free projections stay
provider-free. No migration is required, because the store already keys the
provider. No stored state and no configuration leaf.

The crate is not published as a library API and the only consumer is this
repository, so a change to the published statistics types is not a public
compatibility event.

## 10. Required tests

- Unit — the shares sum to the window's total for a fixture; a window with no
  traffic publishes an empty share, not a division by zero.
- Integration — `rust/tests/public_site_stats_leaderboard.rs` proves the
  share is published with its window and its definition.
- Negative — a fixture whose traffic would name a single upstream publishes
  the ADR's withheld state.
- Guard — the forbidden-column guard fails a projection that selects an
  account, a cost, or a request identity, and still fails a provider
  selection outside the share query.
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

- `docs/api-reference.md` — the statistics section states the provider share
  and what it is measured over.
- `CHANGELOG.md` under Changed — the statistics page publishes a provider
  share, if the ADR admits one.
- The public-deployment roadmap's milestone 37 body and its status row.
- The registry's plan tables, its Public deployment row, and a paragraph
  recording the milestone's activation and closure.

## 13. Acceptance criteria

- The page publishes a provider share for a published window, labelled with
  that window and defined in one sentence.
- The shares sum to the window's total, and a window with no traffic
  publishes an empty share.
- No account, credential, cost, byte count, error text, request identity, or
  member reaches the page.
- The provider-free projections stay provider-free.
- The published models, their windows, their figures, the read budget, the
  cache, and the script-free surface are unchanged.
- No stored state, no configuration leaf, and no migration unless the ADR
  required one.

## 14. Stop conditions

Stop and report rather than improvise when: the ADR is not accepted; the
share can only be produced by an account, a credential, or a cost dimension;
the disclosure rule cannot be applied without a per-window store the instance
does not keep; or the work would publish a provider name anywhere outside the
public statistics page.

## 15. Closure evidence required

- The accepted ADR and the decisions it qualifies.
- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for the share and for the withheld state,
  captured live against a rebuilt instance.
- The evidence that the provider-free projections stayed provider-free.

## 16. Handoff notes

- The ADR is the gate. The store needs nothing here: the provider dimension
  is already in the aggregate key, and the whole milestone is a disclosure
  decision about naming it.
- A share of one is a naming. The ADR's disclosure rule is the difference
  between a market share and an inventory of the instance's upstreams.
- The sibling disclosure plans (M036, and M038 to M041) share this decision
  family; once one record is accepted, they cite it rather than opening
  another.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
