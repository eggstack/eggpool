# Public Deployment Milestone 051 — The model facts the instance supplies

Status: implemented

Repository baseline: `526bc67d`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-51--the-model-facts-the-instance-supplies`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md`
  (accepted; decisions 4 and 5 fix attribution, freshness, hiding, and the rule
  that a third party's claim stays a third party's claim)
- `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md`
  (accepted; decision 7 fixes the fact classes, decision 10 the excluded facts)
- None other is required: the milestone writes what the instance already
  publishes, opens no external source, and changes no protocol.

Primary class: infrastructure, with an operator-visible write path

## 1. Objective

Give the model-info store a producer for the facts the public pages need and
the repository never writes: benchmark observations and the operator's
per-model facts. Today the store, its readers, and its renderers exist, and
nothing writes the rows, so every benchmark panel is structurally empty and the
console renders Family, License, and Release date columns that no source fills.

The milestone supplies those facts from the operator and from the provider raw
row the catalog already persists. It adds no external fetch, no source client,
and no scheduler.

## 2. Why this milestone is ready

No decision is outstanding. ADR-0032 already decides that a third party's score
may be published with attribution and age, and ADR-0036 decides the fact
classes. M041 is closed and owns the store, the projection, and the panel; M048
is a soft consumer, because the public fact sheet reads whatever this milestone
writes. The write path follows existing operator commands and console
mutations.

## 3. Current implementation evidence

- `rust/src/operations/operator.rs::refresh_model_info_from_catalog` is the
  only production writer of `model_info_canonical`. It builds `detail_json`
  from the catalog's `capabilities`, `source_metadata`, `protocol`, and
  `display_name`, and it **replaces** the whole detail object on conflict.
- Nothing writes `detail_json.benchmarks`, `family`, `license`, `modalities`,
  or an external identifier. `rust/src/server/dashboard/render/models.rs`
  reads all of them, so the console shows empty panels rather than wrong ones.
- `rust/src/public_stats.rs::public_benchmarks` reads `detail_json` and
  `model_info_overrides` for a bounded identifier list, honours
  `hide_benchmark_sources`, and drops a row whose name, score, source, or
  timestamp does not parse. `parse_public_benchmarks` requires a finite score,
  a non-empty name and source, and an `observed_at` the timestamp parser
  accepts.
- `model_info_overrides` (migration v38) is read for the hide flag and has no
  writer anywhere in `rust/src`.
- `rust/src/config.rs::ModelInfoSourcesConfig` declares `provider_catalog`,
  `openrouter`, `artificial_analysis`, and `huggingface`, and
  `rust/config.example.toml` documents the last two as metadata and benchmark
  sources. No fetcher exists: the names appear only in configuration, reload
  classification, one status test fixture, and a dashboard label map, and
  `git log -S 'ModelInfoService'` finds no such symbol in `rust/src`'s
  history.
- `plans/161-model-info-enrichment-lifecycle-and-dashboard-truthfulness-corrective-pass.md`
  is a legacy flat plan whose premise is that the external engine exists. It
  does not in this repository, the plan is not in `plans/registry.md`, and a
  pre-251 flat file is immutable. This milestone supersedes its premise by
  supplying facts from the operator, and leaves the external engine deferred.
- `rust/src/operations/operator.rs::repair_model_info` backfills a limits block
  from keys the persistence path does not write. That defect is outside this
  milestone and is recorded as deferred work.

## 4. Invariants that must not regress

- A published benchmark row names the party that produced it and the moment it
  was observed, or it is not published at all.
- An operator's hide flag keeps its effect: a model whose sources are hidden
  publishes no score, and the page states the empty state rather than a zero.
- A third party's score is never presented as this instance's measurement and
  never becomes a routing, admission, ranking, or pricing input.
- A catalog refresh must not destroy an operator-supplied fact.
- The public read path performs no external fetch and adds no query.
- No credential, prompt, request body, or cache key enters the store, the CLI
  output, or a diagnostic.
- The write path is administrator-fenced, CSRF-checked where it is a browser
  action, and audited.
- The stored row validates with the same parser the public reader uses, so a
  written row is a published row.

## 5. Scope

### In scope

- One operator write path for benchmark observations: set, replace by name and
  source, clear, bounded per model.
- One operator write path for the per-model facts the console and the pages
  read: family, license, display name, and an operator note.
- The hide flag on `model_info_overrides`, written through the same surface.
- A merge-preserving catalog refresh that updates the catalog-derived keys and
  leaves operator-supplied keys intact.
- Projection of provider raw-row facts the catalog already persists:
  input modalities, a license when the row carries one, and a listing
  timestamp. Never a release date, never an author, never a knowledge cutoff.
- Validation shared with the public reader for the observation timestamp.
- A truthful startup and `check-config` statement that the external model-info
  sources are inert in this build.
- CLI commands and a console form over the same service functions.

### Explicitly out of scope

- Any external fetcher for OpenRouter, Artificial Analysis, or Hugging Face.
- Re-enabling, re-defaulting, or removing a source configuration leaf.
- An author, family, or release-date inference from a model name or from a
  provider's creation timestamp.
- The limits backfill defect in `repair_model_info`.
- The directory, the pages, and the comparison (M047, M049, M050).
- Any new public figure, disclosure class, or route.

## 6. Required production changes

**One service boundary.** A small operator service owns the read-modify-write of
`detail_json` and the override row, so the CLI and the console share one
validation and one transaction. It never rewrites a key it was not asked to
change.

**Benchmarks.** A set replaces any existing row with the same name and source
and appends otherwise; a clear removes one row or every row for a model; the
per-model row count is bounded (a small constant, at most thirty-two) and an
over-limit write is refused with a typed error. Validation uses the public
reader's rules: a finite score, a non-empty bounded name and source, and an
observation timestamp the public parser accepts.

**Per-model facts.** Family, license, display name, and a note are written into
the detail object with an operator provenance entry and a timestamp. The
console's existing panels read them unchanged.

**The hide flag.** `hide_benchmark_sources` is written in the overrides table,
in the same transaction as the fact it concerns when both are written together.
The public read already honours it.

**The refresh merge.** `refresh_model_info_from_catalog` reads the existing
detail, replaces the catalog-derived keys (capabilities, protocol, display
name when the operator has not declared one, source metadata), and preserves
every operator-supplied key and its provenance. A row that had no detail is
created as today.

**The provider projection.** When the persisted raw row carries an input
modality list, a license, or a creation timestamp, the refresh projects them
under a catalog provenance key. A missing key stays absent. The creation
timestamp is published as a listing timestamp, never as a release date.

**Truthful configuration.** A startup notice and a `check-config` line state,
without naming a secret, that an enabled external model-info source has no
fetcher in this build and publishes nothing from it. The configuration remains
parseable and reload-classified so an existing file keeps working.

**CLI and console.** CLI commands under the existing `modelinfo` group:
`benchmark set`, `benchmark clear`, `fact set`, and `hide-benchmarks`.
The console form on the model detail page posts to the same service through
the existing administrator fence.

## 7. Ordered work packages

### Work package A — The service and its validation

Intent: one write path, one validation, one transaction.

Required changes: the service; the bounded row count; the shared timestamp
validator; the read-modify-write helper; the override write.

Acceptance evidence: unit tests for a valid set, a replacement by name and
source, a clear, an over-limit refusal, an unparseable timestamp, a
non-finite score, and an empty name or source; a transaction test that a
failure leaves the previous detail.

### Work package B — The refresh merge

Intent: a catalog refresh cannot destroy what the operator wrote.

Required changes: the merge in `refresh_model_info_from_catalog`; the
provenance retention; the catalog-key update.

Acceptance evidence: a test that an operator benchmark row survives a refresh,
that a capability update still lands, and that a display name the operator set
wins over the catalog's.

### Work package C — The provider projection

Intent: facts the provider row already carries become visible, and nothing is
inferred.

Required changes: the projection of modalities, license, and listing timestamp
under a catalog provenance key.

Acceptance evidence: tests for a row with each key, a row with none, and a row
whose creation timestamp is present but whose release date is not published.

### Work package D — The CLI and the console form

Intent: an operator can supply a fact without editing the database.

Required changes: the command variants, the runtime adapter, the console form,
the audit entry.

Acceptance evidence: CLI tests for each command and its human and JSON shapes;
console tests for the administrator fence, CSRF, and audit; a secret-free
assertion over the output.

### Work package E — The truthful configuration statement

Intent: the configuration stops promising a source this build does not have.

Required changes: the startup notice; the `check-config` line; the
configuration comment.

Acceptance evidence: a test that an enabled external source produces the
notice and that a disabled one does not; a `check-config` output test; the
deployment-guide paragraph.

## 8. Failure, cancellation, restart, contention semantics

- The write is one transaction; a failure leaves the previous detail and
  provenance.
- Two writers serialize on the database gate; the second sees the first's
  detail, so a read-modify-write cannot lose a key.
- A catalog refresh that races a write serializes on the same gate and then
  merges, so neither loses.
- A restart preserves everything: the facts are durable rows, not generation
  state.
- A row that the public parser cannot read is dropped by the reader and stated
  as an empty benchmark panel; the writer refuses to create one.
- The CLI and the console share the service, so their validation cannot drift.

## 9. Compatibility and migration

No migration: the store and the override table exist. The new CLI commands and
the console form are additive. The refresh merge changes behaviour only by
preserving keys it previously replaced, which is the intended correction. The
configuration remains valid and reload-classified; the new notice is
diagnostic only.

## 10. Required tests

- `rust/tests/operations_o007.rs` or a sibling: the service, the CLI, the
  bound, the replacement, the clear, and the validation.
- `rust/tests/public_site_benchmarks.rs`: a row written through the service
  appears on the public page with attribution and age; a hidden model publishes
  nothing.
- `rust/tests/catalog_refresh.rs` or the model-info target: the refresh merge
  preserves operator keys.
- Dashboard tests: the console form's fence, CSRF, and audit.
- A `check-config` test for the external-source notice.
- A tooling test under `tests/tooling/` that the configuration example and the
  deployment guide agree about the inert sources.

Serial: `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site_benchmarks -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- `docs/deployment.md`: the model-info section states what an operator can
  supply, how hiding works, that the external sources are inert, and that a
  refresh preserves operator facts.
- `docs/api-reference.md`: only if the `modelinfo` command group is documented
  there; the public API is unchanged.
- `CHANGELOG.md`: one entry for the operator supply and the truthfulness fix.
- `AGENTS.md`: the model-info bullet states that the external engine is absent,
  that the store's producer is the operator path, and that a refresh merges.
- `rust/config.example.toml`: the external-source comments state that the
  source publishes nothing in this build.
- `plans/registry.md` and the roadmap: the registration, and the note that the
  legacy plan 161 is superseded in premise.

## 13. Acceptance criteria

- An operator can set, replace, and clear a benchmark row, set per-model facts,
  and hide a model's sources, from the CLI and from the console.
- A written row publishes on the public page with its attribution and age; a
  hidden model publishes the empty state.
- A catalog refresh preserves every operator-supplied fact.
- A provider row that carries modalities, a license, or a creation timestamp
  publishes those facts under a catalog class; nothing is inferred.
- An enabled external source produces a secret-free notice that it publishes
  nothing in this build.
- No external fetch, no new query on the public read path, and no new
  disclosure class.

## 14. Stop conditions

Stop and report rather than improvise when:

- a fact can only be supplied by an external fetch;
- the write would require a second store, a migration, or a new column;
- the public reader would have to change its validation to accept a row the
  writer produces;
- the refresh merge would weaken a catalog-derived fact;
- the configuration change would break an existing file;
- the work would reopen the limits backfill defect or the external engine.

## 15. Closure evidence required

- The service, CLI, and console tests, including the fence, CSRF, and audit.
- The refresh-merge regression test.
- The provider-projection tests.
- A served capture of a benchmark row and of the hidden state.
- The `check-config` and startup notice output with an external source enabled.
- The full serial suite, both Clippy shapes, the no-default-features check,
  and the tooling suite.

## 16. Handoff notes

- The public reader is the authority on what a valid row is; validate with its
  parser, and expose a `pub(crate)` validator rather than duplicating the
  rules.
- `refresh_model_info_from_catalog` currently replaces the detail object. That
  is the defect this milestone's merge fixes; add the regression test before
  the merge so the failure is observed.
- Do not write an author, a release date, or a knowledge cutoff. The author is
  the operator map (ADR-0036 decision 8), and the other two have no source.
- The external engine stays absent. Do not resurrect plan 161's engine inside
  this milestone; a later milestone may add it, with its own decision record.
