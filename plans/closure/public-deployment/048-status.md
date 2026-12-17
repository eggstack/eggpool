# Public Deployment Milestone 048 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/048-the-model-fact-sheet-and-its-provenance.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-48--the-model-fact-sheet-and-its-provenance`

Repository baseline reviewed: `526bc67d` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `1e201b7b` — the implementation commit for the M047 to M053 line: it
  carried the pure fact module, its five fact classes, the limits precedence, the price join, and the benchmark join, together with the other six milestones of the line, this
  closure record, the roadmap rows, the registry rows, and the
  documentation. The change set was created from `526bc67d` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked
  `artifacts/` tree and `mock.pid` are development artefacts and are not
  part of the change set.

## 1. Executive finding

Milestone 048 is closed. One projection now carries the facts a reader needs
in order to compare a published model: the display name, the author, the
context and output limits with their source, the known inputs, the first-seen
time, the published price, and the benchmark rows the store holds. Every
fact states the class it belongs to, so a reader can tell an operator
declaration from an upstream catalogue fact, from a third-party claim, and
from a measurement this instance took itself.

Unknown stays unknown. A fact with no value is absent from the sheet rather
than published as zero, and a model with no published price reads *Not
priced* rather than a free price the store never stated.

The module is pure. It reads nothing and writes nothing; the server adapter
assembles the inputs and hands them over. No new store and no new cache were
added: the sheet reads the stores the instance already keeps.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One pure projection carries the facts | rust/src/public_model_facts.rs:207,325 | pass | The module takes assembled inputs, performs no read and no write, and returns the facts and the one-line fact line. |
| Every fact states its class | rust/src/public_model_facts.rs:42,130 | pass | The five classes are an instance measurement, an operator declaration, an upstream catalogue fact, the operator's author map, and a third-party claim. |
| Unknown is never zero | rust/src/public_model_facts.rs:31,34,207 | pass | An absent fact yields the *Unknown* reading, and a model with no published price yields *Not priced*. |
| The limits follow one fixed precedence with their source | rust/src/public_model_facts.rs:386,411 | pass | The precedence is fixed and every limit carries the source that supplied it. |
| The price join distinguishes an absent price from a free price | rust/src/public_model_facts.rs:512 | pass | A model with no published price reads *Not priced*; a published zero price reads *Free*. |
| The benchmark join is bounded to the page's identifiers | rust/src/public_model_facts.rs:544; rust/src/server/public_site.rs:761 | pass | The summary is built from the rows the reader passed in, which are the page's own models, and the adapter passes that model's own rows rather than an empty set. |
| Each fact carries its one-sentence meaning | rust/src/public_model_facts.rs:70,81,121 | pass | The definitions are code-owned, one sentence each, and the reader looks them up by key. |
| The sheet consumes the stores the instance already keeps | rust/src/public_model_facts.rs:177 | pass | The inputs are assembled by the server adapter; no new store and no new cache were added. |
| The full verification matrix passes with and without default features | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, and the tooling suite all pass. |

## 3. Production implementation evidence

`rust/src/public_model_facts.rs` is the milestone's whole implementation. It
holds the five fact classes, the code-owned definitions with their one-
sentence meanings, the limits precedence, the price join, the benchmark
summary, and the two formatters for token counts and for decimal
micro-dollars. It opens no database and reads no configuration, so it is
testable as pure code and it cannot become a second source of truth.

The server adapter reads the stores the instance already keeps — the model
catalogue, the model-info record, the operator's author map, the tariff
rates, and the benchmark projection — and hands the assembled input to the
module. The renderer in `rust/src/server/public_site.rs:2352` renders the
facts the module returned.

The adapter assembles the benchmark rows for the model the page is about, at
`rust/src/server/public_site.rs:761`, and hands those same rows to the
panel that renders the benchmark table, at
`rust/src/server/public_site.rs:2372`. The sheet and the panel therefore
read one set of rows, and a published score can never appear in the table
while the sheet above it reads as unknown.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_model_facts -- --test-threads=1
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

The focused target `public_model_facts` reported 8 passed and 0 failed,
including the class of every fact, the unknown-is-not-zero rule, the limits
precedence, the price join, and the one-sentence definitions.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| The fact sheet is one pure projection with no state of its own | rust/src/public_model_facts.rs:207 |
| Every published fact states its class | rust/src/public_model_facts.rs:42,130 |
| Unknown is distinct from zero and from absent | rust/src/public_model_facts.rs:31,34 |
| The author comes from the one existing operator map | rust/src/public_model_facts.rs:207 |
| The benchmark join is bounded to the page's own identifiers | rust/src/public_model_facts.rs:544 |
| The sheet and the benchmark panel read the same rows | rust/src/server/public_site.rs:761,2372 |
| No new store, no new cache, and no new configuration leaf | rust/src/public_model_facts.rs:177 |
| The public surface stays server-rendered and script-free | rust/src/server/public_site.rs:2352 |

## 6. Failure and recovery review

The module cannot fail on its own: it has no I/O, so its failures are the
pure function of its inputs. An input that is missing produces an absent
fact, and an input that is present but unusable produces the *Unknown*
reading. Neither is an error, so a partially populated store still renders a
readable sheet.

The server adapter's reads are the only failure point. A failed read leaves
the page's unavailable note rather than a sheet of zeroes, because the
adapter does not substitute a default for a failed read.

Nothing is cached, so there is no stale entry to expire and no identity to
compare: a corrected fact is visible on the next request.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, and no protocol change.
The sheet reads the stores the instance already keeps, so an instance that
upgrades publishes the same facts it already had, with their classes
attached. The public surface's route set, its three gates, its declared
origin, and its content security policy are unchanged.

## 8. Security review

The sheet publishes only what the operator's stores already hold: model
names, limits, input modalities, a listing time, a published price, a
benchmark row with its attribution, and the author the operator configured.
It never publishes a credential, a request body, a prompt, a cache key, or a
provider-private row. The module holds no state and no secret, and the
facts it returns are rendered through the surface's existing escaping.

The author remains the operator's own mapping rather than an inference, so
the sheet cannot publish an author the operator never stated.

## 9. Documentation and operations

`docs/deployment.md` states which facts are published, which class each one
belongs to, and what is deliberately unknown. `CHANGELOG.md` records the
fact sheet and its provenance rules. `AGENTS.md` records that a published
fact states its class and that unknown is never zero.

The tooling guards `tests/tooling/test_public_model_facts.py` and
`tests/tooling/test_public_model_fact_definitions.py` read the module and
fail against a missing class, a definition that is not one sentence, a fact
that publishes zero for an unknown value, and a fact sheet that reads or
writes on its own.

No operator recovery action is required.

## 10. Unresolved findings

Nothing remains outstanding for M048.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | At the review baseline, the per-model pages published figures without saying what kind of fact each one was, so a reader could not tell an operator declaration from an upstream catalogue fact, and an unknown limit was indistinguishable from a measured zero. | A reader could read an absent limit as a limit of zero, and could not tell who asserted a figure. | Resolved by this milestone: every fact carries its class, and an unknown value stays unknown. |
| low | The closure visual verification found that the adapter assembled the benchmark fact with an empty row set, so the sheet's benchmark row read *Unknown* on a model whose benchmark panel listed a score directly beneath it. | The page contradicted itself: the sheet denied a score the same page published. | Resolved during closure: the adapter now passes the model's own rows to the sheet and to the panel, and `rust/tests/public_site_models.rs` pins that they agree. |

## 11. Roadmap disposition

Milestone 048 closes. One pure projection carries the comparison facts,
each with its class, the limits precedence, the price join, and the
benchmark join, with no new store and no new cache. Roadmap row 48 reads
`closed`, and the implementation plan status is `implemented`.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; five rows in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M051; the most-recently-closed summary line, which
  now names this milestone; and a dated registration paragraph.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 48's row in the
  milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/048-the-model-fact-sheet-and-its-provenance.md`:
  the plan, whose status is `implemented`.
