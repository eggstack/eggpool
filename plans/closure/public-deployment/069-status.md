# Public Deployment Milestone 069 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/069-model-info-cli-and-operator-documentation-truthfulness-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-69--model-info-cli-and-operator-documentation-truthfulness-corrective`

Repository baseline reviewed: `4b00027fefdfda05f3046a51034232495e5a82c4` (branch `feat-auto-20261227-6c81a78f`).

Implementation commits or pull requests:

- None — the implementation is in the working tree on branch `feat-auto-20261227-6c81a78f` relative to `4b00027fefdfda05f3046a51034232495e5a82c4`; no commit, stage, or push was performed.

## 1. Executive finding

Milestone 069 is closed. The CLI reference, the deployment Model information command
block, the architecture operator-path list, and the clap help comments now match the
implemented `eggpool modelinfo` parser and handler semantics. Every documented
invocation parses with the real parser to the intended subcommand and flags or
positionals, and obsolete positional fact/benchmark commands and per-source
`hide-benchmarks <source>` forms are rejected by the new executable docs-to-parser
drift test. The docs state the real rules: `fact set` needs at least one field on an
existing catalog model, omitted fields leave existing values unchanged, a supplied
blank value is refused, and writes are audited; `benchmark set` requires all four
flags and is bounded at 32 rows per model; `benchmark clear` pairs `--name` and
`--source` or omits both, refusing a lone flag with `InvalidBenchmarkSelector`;
`hide-benchmarks` requires `--hidden <true|false>`, applies to every benchmark
source for one model, keeps stored rows, and is audited; the status vocabulary matches
the validator; no external refresh or per-source hide claim remains. Clap help carries
the same semantics with no command, flag, default, output, exit-code, handler, or
frozen 76-command matrix change.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Every command example in `docs/cli-reference.md` and the `docs/deployment.md` Model information block parses with the real CLI parser to the intended command/flags/positionals; obsolete positional forms and `hide-benchmarks <source>` fail; extraction is non-empty and fails loudly | `rust/tests/modelinfo_cli_docs.rs`, `docs/cli-reference.md`, `docs/deployment.md` | pass | `modelinfo_cli_docs` 3 passed; the test extracts commands from fenced blocks and backticked table cells, substitutes fixed placeholders, expands optional groups/alternations, asserts all nine command shapes, and rejects obsolete forms. |
| The docs accurately state fact-set requirements/existing model/omitted-field and blank behavior/audit, benchmark-set flags, clear pair/all/lone-flag error, hide all-source/retained/republish behavior, 32-row bound, valid statuses, and no external or per-source claim | `docs/cli-reference.md`, `docs/deployment.md`, `tests/tooling/test_model_info_documentation.py`, `rust/src/operations/model_info_facts.rs` | pass | `test_model_info_documentation.py` contributes 10 passing tests and parses the 32-row bound and status vocabulary from crate constants. Verified nuance: CLI `fact set` refuses an explicitly supplied blank field (`EmptyFact`) while omitted fields leave existing values unchanged; the console form's blank-field meaning (unchanged) is stated separately and truthfully. |
| `architecture/deep-dive-model-info.md` lists the full operator command set with the console facts form and no longer says the read/refresh subset is the only mutation path | `architecture/deep-dive-model-info.md`, `tests/tooling/test_model_info_documentation.py` | pass | The deep-dive lists aliases, list, show, refresh (including `--provider-catalog-only`), repair, fact set, benchmark set, benchmark clear, hide-benchmarks, and the console form; the guard asserts every phrase and the absence of the old sole-mutation claim. |
| Clap help text is truthful; no command/flag/default/requiredness/output/exit-code/handler change exists; `cli_contract` and the frozen 76-command matrix are unchanged and passing | `rust/src/cli.rs`, `rust/tests/cli_contract.rs`, `tests/fixtures/cli/contract-matrix.json` | pass | `cli_contract` 7 passed; the CLI matrix file is unmodified and the guard confirms its six original `modelinfo` rows are intact. |
| The tooling guard passes and fails on a deliberately restored stale/per-source form; focused/full serial tests, both Clippy profiles, no-default check/clippy, Ruff/pyright/tooling pytest, and release-doc validation pass | Section 4 | pass | All final commands exited 0; full suite 143 binaries/2,531 passed; tooling 1,044 passed (1 skipped). |
| `--provider-catalog-only` wording matches the landed M066 runtime behavior and is not falsely claimed before M066 | `rust/src/runtime.rs:1817`, `docs/cli-reference.md`, `docs/deployment.md`, `architecture/deep-dive-model-info.md` | pass | M066 landed the runtime branch that runs only the provider catalog refresh and reports zero canonical/alias counts; the docs and help describe that behavior and the full unflagged sweep. |
| No schema/migration/config/public-feature change or secret in docs/tests exists | `rust/assets/db/schema_manifest.json`, `docs/cli-reference.md`, `docs/deployment.md`, `rust/tests/modelinfo_cli_docs.rs` | pass | Schema head remains v91; only help comments and documentation/guards changed; examples contain placeholders and no real credentials. |

## 3. Production implementation evidence

- `rust/src/cli.rs` carries truthful doc comments on `ModelInfoCommand` and the
  nested benchmark/fact enums and flags: `--provider-catalog-only`, fact field rules,
  benchmark required flags and 32-row bound, clear pairing/lone-flag error, hide
  semantics, and audit behavior. No field, variant, default, attribute, or parser
  shape changed.
- `docs/cli-reference.md` replaces the stale verification note with a parser and
  `--help` pointer, lists every exact `eggpool modelinfo` command form with real
  flags, and adds a Model information command-notes section covering statuses,
  fact/benchmark/clear/hide/refresh/audit/bound behavior, `--json`, and `--config`.
- `docs/deployment.md` replaces the Model information CLI block with the exact
  commands and corrects the hide paragraph to all-source per-model hiding, retained
  rows, republishing, typed lone-flag refusal, and fact/benchmark semantics; it
  preserves M066's lifecycle/config paragraphs and M067's fact/provenance wording.
- `architecture/deep-dive-model-info.md` lists the complete operator command set and
  console form and removes the old read/subset and sole-mutation wording.
- `rust/tests/modelinfo_cli_docs.rs` (3 tests) extracts documented commands and
  parses them with the real clap parser, asserts non-empty extraction, expected
  command shapes, obsolete-form rejection, and truthful help phrases.
- `tests/tooling/test_model_info_documentation.py` (10 tests) guards stale release
  verification, exact command forms, old positional and per-source hide absence,
  hide/retain/republish semantics, fact/benchmark/audit/32-row semantics, validator
  status vocabulary, no external-refresh claims, deep-dive operator paths, clap help
  anchors, and the frozen CLI matrix rows.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-test-state.XXXX); XDG_STATE_HOME="$TMPH/state" EGGPOOL_RUNTIME_DIR="$TMPH/runtime" cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- Formatting, strict default Clippy, no-default check, and strict no-default Clippy:
  exit 0.
- Full isolated serial workspace suite: 143 binaries reported `test result: ok`;
  2,531 passed, 0 failed, 72 ignored; exit 0.
- Focused targets from the final tree: `modelinfo_cli_docs` 3 passed;
  `cli_contract` 7 passed; `operations_o007` 19 passed; `model_info_facts` 8 passed.
- Tooling: full `pytest tests/tooling/` 1,044 passed, 1 skipped in 144.05s; the new
  `test_model_info_documentation.py` contributes 10 passing tests; Ruff format/check,
  pyright, `validate_release_docs.py` (7 documents, 0.9.0), and `git diff --check`
  pass.
- Deliberate-revert demonstration (captured during implementation): restoring the
  obsolete command row `| eggpool modelinfo hide-benchmarks <source> | Hide one
  benchmark source from the published pages without deleting its rows; audited |` in
  `docs/cli-reference.md` made `pytest tests/tooling/test_model_info_documentation.py`
  fail (3 failed, 7 passed) and made `modelinfo_cli_docs` fail (1 failed, 2 passed)
  because the documented form was missing `--hidden`. Restoring the file passed all
  10 tooling tests and all 3 drift-test tests.
- The shared template edits also required re-locking
  `rust/assets/runtime-manifest.json` for `rust/config.example.toml` and
  `rust/config.sbc.example.toml`; `build_manifest` passed 4/4 and the final full suite
  passed. A parent-side fix to the retired-key test assertion in `rust/src/runtime.rs`
  (assert one bounded check line and each key once, not a comma count) and a
  `CanonicalRowColumns` alias in `rust/tests/model_info_lifecycle.rs` cleared the
  remaining workspace Clippy/test blockers before the final full run.
- `cargo deny` was not run; no dependency or feature changed. No required command was
  skipped.

## 5. Invariant review

- The CLI parser surface is unchanged: no command, flag, positional, default,
  requiredness, output shape, exit code, or handler semantics changed; only doc
  comments and docs/help text changed.
- The frozen 76-command CLI matrix is unchanged and `cli_contract` passes.
- The docs-to-parser test derives commands from the docs, fails on empty extraction,
  uses the real parser, and fails on obsolete forms; it does not depend on an
  installed binary path.
- The documentation states the truthful blank distinction (CLI omitted fields
  unchanged, supplied blank refused; console form blank means unchanged) and no
  external refresh or per-source hide claim.
- `--provider-catalog-only` wording matches M066's landed runtime branch rather than
  promising behavior before it existed.

## 6. Failure and recovery review

- A drifted documented command, missing `--hidden`, or restored obsolete positional
  form now fails the drift test or tooling guard loudly rather than passing silently;
  the deliberate-revert runs demonstrate both failures.
- The extractor expands optional `[...]` groups and `<a|b>` alternations
  deterministically and substitutes fixed placeholders; missing anchors or empty
  extraction fail the test.
- No runtime failure mode changed because no CLI behavior changed; `cli_contract`
  and the frozen matrix continue to cover parser/help behavior.

## 7. Migration and compatibility review

- No schema, migration, configuration leaf, stored value, route, query, or CLI
  behavior changed; only help comments, Markdown docs, and tests/guards changed.
- The documentation's blank-value semantics were corrected to match the
  implementation exactly: CLI `fact set` refuses an explicitly supplied blank value
  with `EmptyFact` and leaves omitted fields unchanged; the console form treats a
  blank field as unchanged. Both statements are now documented and guarded.
- `--provider-catalog-only` is documented against M066's landed runtime branch: it
  updates only the provider catalog and reports zero canonical/alias counts; the
  unflagged full sweep remains as implemented.
- Rollback is a docs/help/test revert with no data migration; no compatibility risk.

## 8. Security review

- No new endpoint, input, credential path, or parser surface was added; the change is
  documentation/help text and tests.
- No secret, token, password, prompt, or raw body appears in docs, examples, clap
  help, or tests; examples use fixed placeholders such as `<model_id>`, `<name>`,
  and `<source>`.
- The tooling guard reads repository files only and fails on stale external-refresh or
  per-source-hide claims; the drift test uses the in-process parser without a live
  database or network.

## 9. Documentation and operations

- Corrected operator docs: `docs/cli-reference.md` (exact modelinfo forms, parser/
  help pointer, command notes), `docs/deployment.md` (Model information CLI block,
  hide paragraph, cross-references), and `architecture/deep-dive-model-info.md`
  (complete operator paths and console form).
- Help text: `rust/src/cli.rs` doc comments only; no option change.
- New tests/guards: `rust/tests/modelinfo_cli_docs.rs` (3 tests),
  `tests/tooling/test_model_info_documentation.py` (10 tests).
- The closure record, implementation plan header, roadmap section 12 row/body, and
  registry are updated in this same change set; M066's lifecycle/config paragraphs
  and M067's fact/provenance wording are preserved.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The executable docs-to-parser drift test covers documented `eggpool modelinfo` invocations; other CLI command families rely on the existing frozen contract matrix and `cli_contract` tests. | Future documentation drift outside modelinfo is not checked by this extractor. | None for M069; extend the extractor only with its own milestone. |
| low | The CLI supplied-blank refusal and the console blank-unchanged behavior are stated truthfully in separate places for their respective surfaces. | A reader of one surface gets the accurate behavior for that surface; comparing both requires reading both notes. | None for M069; the distinction is explicit in `docs/cli-reference.md`, `docs/deployment.md`, and the console form copy. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 069 is closed. The model-info CLI documentation, command block,
architecture operator paths, clap help, executable drift test, and tooling guard are
implemented and verified against the acceptance criteria with no parser or frozen
matrix change. Correctives M066, M067, and M068 are closed through their own records;
the public-deployment roadmap remains active for M010 (conditionally closed) and M008
(blocked).

## 12. Registry updates

`plans/registry.md`, the public-deployment roadmap, the implementation plan, and
this record are updated in the same change set: the dependency-ready Public
deployment M069 row reads `implemented` with a closed-through note; the plan header
reads `Status: implemented`; the roadmap section 12 row reads `closed` with this
record and a dash blocker; the roadmap body states the closure; the registry's active
public-deployment roadmap row records M066–M069 as closed; and the recently-closed
table gains the Public deployment M069 row. No historical closure record is
rewritten.
