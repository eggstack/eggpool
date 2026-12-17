# Public Deployment Milestone 051 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/051-the-model-facts-the-instance-supplies.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-51--the-model-facts-the-instance-supplies`

Repository baseline reviewed: `526bc67d` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `1e201b7b` — the implementation commit for the M047 to M053 line: it
  carried the audited fact-supply service, the merge-preserving catalogue refresh, the command-line surface, and the truthful configuration notice, together with the other six milestones of the line, this
  closure record, the roadmap rows, the registry rows, and the
  documentation. The change set was created from `526bc67d` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked
  `artifacts/` tree and `mock.pid` are development artefacts and are not
  part of the change set.

## 1. Executive finding

Milestone 051 is closed. The model-info store now has a producer: one
audited service writes benchmark rows, per-model facts, and the hidden
benchmark sources, from the console and from the command line. A benchmark
row is written through the public reader's own validation, so a written row
is a published row, and the row count is bounded at thirty-two per model.

The catalogue refresh now merges rather than replaces, so an operator's
facts and their provenance survive it, and the provider row's own facts —
the input modalities, the licence, and the listing time — are projected
under the catalogue's scope. The refresh never publishes a release date, an
author, or a knowledge cutoff that no source states.

The configuration is now truthful. This build has no external model-info
engine: an enabled external source publishes nothing, and the configuration
example, the startup warning, and the check-config line say so instead of
describing a fetcher that does not exist.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One audited service is the only producer | rust/src/operations/model_info_facts.rs:70,154,243,357 | pass | The benchmark, clear, fact, and visibility writes live in one module, and the console and the command line both call it. |
| A written benchmark row is a published row | rust/src/operations/model_info_facts.rs:70 | pass | The writer calls the public reader's own validity check before it stores the row. |
| The benchmark row count is bounded | rust/src/operations/model_info_facts.rs:15 | pass | At most thirty-two rows per model, with the name and the source length bounded as well. |
| Every write is audited | rust/src/operations/model_info_facts.rs:519 | pass | Each write carries its own audit row inside its transaction. |
| A refresh merges and never weakens a catalogue fact | rust/src/operations/operator.rs:330 | pass | The refresh reads the stored record, updates the catalogue's keys, and keeps the operator's keys and their provenance. |
| The provider row's facts are projected | rust/src/operations/operator.rs:330 | pass | The input modalities, the licence, and the listing time are published under the catalogue's scope. |
| Nothing is inferred that no source states | rust/src/operations/operator.rs:330 | pass | No release date, no author, and no knowledge cutoff is published by the refresh. |
| The operator's provenance is readable by the refresh | rust/src/operations/model_info_facts.rs:375 | pass | The operator's scope is written under `sources`, beside the catalogue's own scope, which is where the refresh reads it. |
| The external sources are inert and the build says so | rust/src/config.rs:2254; rust/src/runtime.rs:3030,3036 | pass | An enabled external source publishes nothing, and the configuration example, the startup warning, and the check-config line state it. |
| The full verification matrix passes with and without default features | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, and the tooling suite all pass. |

## 3. Production implementation evidence

`rust/src/operations/model_info_facts.rs` is the milestone's service. It
holds `set_benchmark`, `clear_benchmarks`, `set_facts`, and
`set_hide_benchmark_sources`, the bound on the benchmark rows, and the audit
writes. `mark_operator_provenance` records the operator's facts under the
`sources` scope of the stored record, beside the catalogue's own scope.

The console form is `rust/src/server/dashboard/model_facts.rs:34`, on the
model's detail page in the console. The command-line surface is the
`modelinfo` command group at `rust/src/cli.rs:668`, dispatched from
`rust/src/runtime.rs:1700` with a reserved local actor.

`rust/src/operations/operator.rs:330` is the refresh. It reads the stored
record, merges the catalogue's facts into it, protects the keys the operator
owns, projects the provider row's own facts, and writes the merged record.
It never replaces the whole detail object with a catalogue-only one.

`rust/src/config.rs:2254` states the truth about the external sources, and
`rust/src/runtime.rs:3030` and `rust/src/runtime.rs:3036` surface it at
startup and in the check-config line.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test model_info_facts -- --test-threads=1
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

The focused target `model_info_facts` reported 8 passed and 0 failed,
including the audited writes, the reader's validation, the operator's
provenance scope, and the merge-preserving refresh.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| One service boundary, two operator surfaces | rust/src/operations/model_info_facts.rs:70,154,243,357 |
| A benchmark row is validated by the public reader's own rules | rust/src/operations/model_info_facts.rs:70 |
| The benchmark row count is bounded | rust/src/operations/model_info_facts.rs:15 |
| Every write is audited | rust/src/operations/model_info_facts.rs:519 |
| The refresh merges and never replaces the operator's facts | rust/src/operations/operator.rs:330 |
| The operator's provenance is readable by the refresh | rust/src/operations/model_info_facts.rs:375 |
| No release date, author, or knowledge cutoff is inferred | rust/src/operations/operator.rs:330 |
| No migration and no external fetch | rust/src/operations/model_info_facts.rs:70 |
| The configuration does not promise a fetcher that does not exist | rust/src/config.rs:2254 |

## 6. Failure and recovery review

Each write is one transaction, so a refused row, a failed audit insert, and
a failed store write leave the record exactly as it was. A benchmark row
that the public reader would refuse is refused by the writer too, so the
store cannot hold a row the page would not publish.

Clearing the benchmark rows removes the rows and keeps the operator's facts,
and hiding a source removes that source's rows from the published pages
without deleting them, so a hidden row can be published again without being
re-supplied.

A refresh that fails leaves the previous record in place; a refresh that
succeeds cannot weaken an operator's fact, because the operator's scope is
read before the catalogue's keys are written. The refresh is not a
replacement path, so a partial refresh is not observable.

## 7. Migration and compatibility review

No migration, no configuration leaf for the operator's facts, and no protocol
change. The service writes the store that already existed, so an instance
that upgrades keeps the facts it already had, and an instance that never
used the service is unchanged.

The configuration's external model-info leaves keep their names and their
shape. Their meaning is now accurate rather than aspirational: an enabled
external source publishes nothing, and the startup check says so.

## 8. Security review

Every write is administrator-fenced, CSRF-checked on the console path, and
audited with the acting operator as the actor; the command-line path uses the
reserved local actor. The service stores facts about models only: a fact's
key and value, a benchmark's name, score, source, and observation time, and
the hidden source list.

No credential, prompt, request body, cache key, or provider-private row is
stored, and the diagnostics stay secret-free. A benchmark row's source is
published with its attribution and observation age, which is the rule
ADR-0032 already decided for the panel.

The external source path cannot reach the network, because no fetcher exists;
the configuration cannot enable a fetch that is not implemented.

## 9. Documentation and operations

`docs/deployment.md` states what an operator can supply, how hiding works,
that the external sources are inert, and that a refresh preserves the
operator's facts. `docs/cli-reference.md` lists the four new commands.
`CHANGELOG.md` records the operator supply and the truthfulness fix.
`AGENTS.md` records that the store's producer is the operator path, that no
external fetcher exists in this build, and that a refresh merges.
`rust/config.example.toml` states that an enabled external source publishes
nothing in this build.

The tooling guard `tests/tooling/test_model_info_supply.py` reads the
service, the refresh, the configuration, and the two operator surfaces, and
fails against a second service boundary, a writer that does not use the
reader's validation, a refresh that replaces the whole detail object, a
refresh that publishes a release date, and a configuration that promises a
fetcher.

No operator recovery action is required: the service is the only producer,
and clearing the operator's facts restores the previous published state.

## 10. Unresolved findings

Nothing remains outstanding for M051.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | At the review baseline, no producer wrote benchmark rows or per-model facts, so the store and its readers existed with nothing to read, and the configuration example described an external enrichment engine that is not in this build. | The instance could not describe a model beyond what its catalogue happened to hold, and the configuration promised a source that publishes nothing. | Resolved by this milestone: one audited service produces the facts, the refresh merges, and the configuration and the startup check state that no external fetcher exists. |

## 11. Roadmap disposition

Milestone 051 closes. The operator can supply the facts about a model, the
refresh merges rather than replaces, and the configuration is truthful about
the inert external sources. The legacy flat plan 161's premise — an external
enrichment engine — stays superseded in premise. Roadmap row 51 reads
`closed`, and the implementation plan status is `implemented`.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; five rows in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M051; the most-recently-closed summary line, which
  now names this milestone; and a dated registration paragraph.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 51's row in the
  milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/051-the-model-facts-the-instance-supplies.md`:
  the plan, whose status is `implemented`.
