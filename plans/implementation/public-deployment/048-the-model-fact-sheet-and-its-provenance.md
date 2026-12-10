# Public Deployment Milestone 048 — The model fact sheet and its provenance

Status: implemented

Repository baseline: `526bc67d`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-48--the-model-fact-sheet-and-its-provenance`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md`
  (accepted; decisions 7-9 are the contract this milestone implements)
- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md`
  (decisions 3-5: the author map, third-party attribution, and the rule that a
  mapping correction reshapes published figures)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md`
  (decision 4: every published figure carries a one-sentence definition)

Primary class: capability

## 1. Objective

Produce one projection that answers, for a published model, the facts a reader
needs in order to compare it: its display name, its author, its context and
output limits with the source of each, the inputs it accepts, when this
instance first saw it, its published price per million tokens, and its
benchmark rows when the store holds any. Every fact states which kind of fact
it is, and a fact the instance does not hold is published as unknown rather
than as zero or as an omission.

The milestone produces the projection and its rendering contract. It renders
the facts inside the pages M049 owns, and it does not add a supply: M051 gives
the store the facts it never receives.

## 2. Why this milestone is ready

M047 is the only hard dependency, and ADR-0036 is accepted. Every source this
projection reads already exists and is already bounded:

- the in-memory catalog identity carries display name, capabilities, and
  effective limits with their source strings;
- the routing policy snapshot carries the operator's metadata overlay;
- `models.first_seen_at` is durable;
- `public_rates` already projects the tariff rate for the pricing page;
- `public_benchmarks` already reads benchmark rows with attribution and age,
  and already honours the per-model hide flag;
- the operator author map is already a live-reloadable fact with a cache
  identity (the M046 correction).

No decision is outstanding. The milestone publishes facts the instance already
selects or declares; it opens no new class of fact.

## 3. Current implementation evidence

- `rust/src/catalog/cache.rs::ModelIdentity` carries `display_name`,
  `capabilities`, and `limits: EffectiveModelLimits`; `EffectiveModelLimits`
  carries `context_tokens`, `input_tokens`, `output_tokens`, an `enforce`
  flag, and a source string per figure.
- `rust/src/catalog/cache.rs::parse_limits` re-derives limits at hydration from
  keys in the persisted capabilities JSON and the provider raw row; the
  persisted capabilities JSON itself carries only tools, vision, and thinking.
  A second parser must not be written beside this one.
- `rust/src/routing_policy.rs::RoutingPolicySnapshot::metadata_override`
  answers the operator overlay (display name, context, input, output) with the
  provider scope before the global scope.
- `rust/src/db/repositories.rs::CatalogModel` carries `source_metadata`,
  `first_seen_at`, and `last_seen_at` for the durable row.
- `rust/src/public_site_content.rs::PublicRate` and `public_rates` project the
  input, output, cache-read, and cache-write price per million tokens, a
  `free` flag, and an `upper_bound` flag.
- `rust/src/public_stats.rs::public_benchmarks` reads
  `model_info_canonical.detail_json` and `model_info_overrides` for at most
  `PUBLIC_BENCHMARK_MODEL_LIMIT` identifiers, honours
  `hide_benchmark_sources`, and attaches attribution and observation age
  through `parse_public_benchmarks` and `observed_age`.
- `rust/src/config.rs::PublicStatsConfig::model_authors` is the operator author
  map; `rust/src/public_stats.rs::project_author_shares` consumes it.
- `rust/src/server/dashboard/render/models.rs` renders `family`, `license`,
  `release_date`, `modalities`, and `external_ids` from the model-info detail,
  and no writer produces any of them. They are not published by this
  milestone.

## 4. Invariants that must not regress

- Every published fact names its class, and unknown is distinct from zero and
  from absent.
- No fact is averaged, merged, or derived across classes: a third party's
  benchmark score is never combined with this instance's traffic figure.
- A benchmark row is published only with its attribution and its age, and only
  when the operator has not hidden the model's sources.
- The author is one fact: the operator map. The fact sheet and the author share
  cannot disagree, and a corrected map reaches both on the next request.
- The price published is the tariff rate the pricing page already publishes,
  with the free flag and the upper-bound marker preserved.
- No account, provider, credential, cost-to-serve, member, request identity, or
  error text enters the projection.
- The public read path performs no external fetch and no per-model query
  fan-out.
- A model page for a model with no traffic still renders; it states the empty
  window rather than omitting the model or publishing a zero as a measurement.

## 5. Scope

### In scope

- One facts module producing a per-model fact sheet and a bounded list form.
- Fact classes and their published labels.
- Limits precedence and source labelling.
- Modalities derived only from facts the catalog holds.
- The first-seen fact, labelled as this instance's first observation.
- The price join.
- The benchmark join for one or two identifiers.
- One-sentence definitions for every fact.
- Rendering helpers the pages and the comparison share.

### Explicitly out of scope

- Any producer for benchmarks, author, family, license, or release date (M051).
- The directory page and the per-model page layout (M049).
- The comparison form (M050).
- `/v1/models` metadata, which stays unchanged.
- Per-model unique users, retention, geography, cost, and session facts, which
  remain deferred under ADR-0029 decision 7.
- A new cache; see section 8.
- A console preview of the public fact sheet.

## 6. Required production changes

**One facts module.** It takes the published identifiers and the operator
author map, and answers an ordered structure per model. It reads the catalog
identity and the operator overlay from the routing and catalog snapshots, the
first-seen fact from the durable row, the rate from the existing projection,
and the benchmark rows from the existing bounded read.

**Fact classes.** Each fact carries a class and a published label: this
instance's measurement, the operator's declaration, the upstream catalog, the
operator's author map, or a third party's claim. The renderer never prints a
figure without its class where the class is not obvious from the panel.

**Limits.** Precedence is the operator overlay, then the catalog's effective
limit, then unknown. The published source label maps the catalog's source
strings: `static_config` and an operator overlay read as operator, a
provider-derived source reads as catalog, and `unknown` reads as unknown. The
projection consumes the existing effective limit; it does not parse provider
JSON itself.

**Modalities.** Publish only what the catalog holds: vision support as an image
input, tool support as a tool input, and a provider-supplied input-modality list
when the raw row carries one. A model whose modalities are unknown publishes
unknown. No modal is inferred from a model name.

**First seen.** Publish `first_seen_at` as "first seen here", never as a
release date. A release date, a knowledge cutoff, a family, and a license are
not published by this milestone because no source supplies them.

**Price.** Join the existing rate projection by model identifier; publish
input, output, cache read, and cache write per million tokens, the free flag,
and the upper-bound marker. A model with no rate publishes "not priced" rather
than a zero.

**Benchmarks.** Call the existing bounded read with the identifiers of the page
or the pair, not with the whole directory. The directory's compact line carries
no benchmark row and no per-model detail JSON, so the existing twenty-five
identifier bound is never exceeded and needs no change.

**Definitions.** Every fact gains a one-sentence definition in the shared
methodology renderer, so a page and the comparison state the same contract.

**No new cache.** The per-model page reads one catalog identity, one durable
row, one rate projection, and at most one benchmark read; the comparison reads
two. The directory's list form reads the in-memory snapshot and the rate
projection once. Measurement in closure decides whether a cache is justified;
if one is added, its identity carries the operator overlay revision, the
author map, and the rate revision.

## 7. Ordered work packages

### Work package A — The per-model fact sheet

Intent: one structure answers every fact for one model, with its class.

Required changes: the module; the class vocabulary; limits precedence; the
modalities and first-seen facts; the price join.

Acceptance evidence: unit tests per fact for a known value, an unknown value,
and an operator-overridden value; a test that a zero price and an absent price
are distinct.

### Work package B — The benchmark join

Intent: a published model's scores appear with attribution and age, and only
when the operator allows them.

Required changes: the bounded read call, the hide-flag handling, the
attribution and age rendering.

Acceptance evidence: tests for a model with rows, with no rows, with hidden
sources, and with an unparseable row; a test that the call receives at most the
page's identifiers.

### Work package C — The list form

Intent: the directory can render a compact line for every published model
without a per-model query.

Required changes: one snapshot read, one rate projection, no detail JSON.

Acceptance evidence: a query-count test that the list form issues a fixed
number of reads independent of the number of published models, and a test that
the list carries no benchmark or detail fact.

### Work package D — The shared definitions and rendering helpers

Intent: a page and the comparison state the same definition for the same fact.

Required changes: the definitions block, the fact-class label helper, the
share/unknown/zero rendering rules.

Acceptance evidence: a tooling guard that every published fact has exactly one
definition sentence, in the shape the M034 guard uses; renderer tests for
unknown, zero, free, and upper-bound.

### Work package E — The one author fact

Intent: the fact sheet and the author share cannot disagree.

Required changes: one lookup used by both; the period cache keeps the map in
its identity.

Acceptance evidence: a test that a corrected map changes both the share and the
fact sheet on the next read, and that the period cache still serves an
unchanged map from the cache.

## 8. Failure, cancellation, restart, contention semantics

- The projection is a read; it mutates nothing and holds no lock across an
  await beyond the snapshot it takes.
- An unreadable durable row or rate projection yields a typed error the caller
  renders as "figures unavailable" rather than as unknown facts, so a store
  failure is not published as a model fact.
- A model the catalog no longer knows is not rendered: the page answers with
  the uniform unknown-model response.
- A corpus change (a renamed display name, a changed limit) reaches the page on
  the next request because nothing is cached in this milestone; the author map
  already reaches the author share on the next request through M046.
- A slow benchmark read does not block the traffic figures: the renderer emits
  the fact sheet and the window cards independently.

## 9. Compatibility and migration

No migration, no configuration leaf, and no stored state. The projection reads
existing tables and existing snapshots. If a later milestone adds a cache or a
supply, it extends this projection rather than replacing it.

## 10. Required tests

- `rust/tests/public_model_facts.rs` (new target): per-fact precedence, unknown
  versus zero, price join, modalities, first seen, benchmark attribution and
  hiding, and the list-form query bound.
- `rust/tests/public_site_benchmarks.rs`: the hide flag and the bounded call
  are unchanged for the statistics page.
- `rust/tests/public_site_stats_period.rs`: the author share and the fact
  sheet agree after a map correction.
- Renderer tests in the public-site target: one definition per fact, unknown
  and free rendering, no forbidden fact.
- A tooling test under `tests/tooling/` for the definition guard.

Serial: `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_model_facts -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- `docs/deployment.md`: the public-site section states which facts are
  published, which class each belongs to, and what is deliberately unknown.
- `docs/api-reference.md`: only if the fact classes reach an existing documented
  surface; `/v1/models` is unchanged.
- `CHANGELOG.md`: one entry for the fact sheet and its provenance rules.
- `AGENTS.md`: the public-site bullet gains the rule that a published fact
  states its class and that unknown is not zero.

## 13. Acceptance criteria

- A published model's page states its display name, author, context and output
  limits with a source label, its known inputs, its first-seen date, its
  published price, and its benchmark rows when held.
- A fact the instance does not hold renders as unknown, and no published zero
  stands in for an absent fact.
- Benchmarks render with attribution, age, and the operator's hide rule.
- The author shown on the page equals the author the share attributes.
- The list form renders a compact line for every published model with a fixed
  number of reads.
- No account, provider, credential, cost-to-serve, member, or request fact is
  published.

## 14. Stop conditions

Stop and report rather than improvise when:

- a fact cannot be published without a new disclosure decision;
- the only available source for a fact is an external fetch;
- the effective limit cannot be read without a second parser beside
  `parse_limits`;
- the benchmark read would need a bound above the existing identifier limit;
- the author would need a second authority beside the operator map;
- a definition cannot be stated in one sentence.

## 15. Closure evidence required

- The per-fact precedence tests and the unknown-versus-zero tests.
- The benchmark attribution, age, and hide tests.
- The author-agreement test across the fact sheet and the share.
- The list-form query-count evidence.
- The definition guard failing against a two-sentence or missing definition.
- The full serial suite, both Clippy shapes, and the tooling suite.
- A served-markup capture of a model page's fact strip and of a benchmark row.

## 16. Handoff notes

- Do not write a second limits parser: `parse_limits` and
  `EffectiveModelLimits` are the authority, and the operator overlay is applied
  through the routing snapshot.
- The benchmark read is bounded; keep the directory's line free of it.
- "First seen here" is not "released". A release date has no source in this
  repository and must not be inferred from a provider's creation timestamp.
- The M046 cache identity already carries the author map for the period
  projection; do not add a second copy of that identity.
