# Public Deployment Milestone 69 — Model-info CLI and operator documentation truthfulness corrective

Status: implemented

Repository baseline: `4b00027fefdfda05f3046a51034232495e5a82c4` (branch `feat-auto-20261227-6c81a78f`), schema head v91.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-69--model-info-cli-and-operator-documentation-truthfulness-corrective`

Corrective authority:

- Corrective over Public deployment M051 (`plans/implementation/public-deployment/051-the-model-facts-the-instance-supplies.md`) and its closure (`plans/closure/public-deployment/051-status.md`). M051's accepted CLI commands, operators, write semantics, and bounds remain as written; this milestone corrects the operator documentation and CLI help that describe them and adds executable drift guards.
- Corrective over the model-info documentation statements introduced around M048 (`plans/implementation/public-deployment/048-the-model-fact-sheet-and-its-provenance.md`) and M051 where they list operator commands. No fact definition, command, flag, validation rule, or behavior changes.
- `plans/161-model-info-enrichment-lifecycle-and-dashboard-truthfulness-corrective-pass.md` remains immutable pre-251 history and is not authority; this milestone does not revive its external engine premise.
- The source findings are the model-metadata review at the baseline above: `docs/cli-reference.md` claims verification against an old 0.8.3 help and lists wrong positional forms and wrong hiding semantics; `docs/deployment.md` repeats the wrong examples and per-source hiding claim; `architecture/deep-dive-model-info.md` lists only the read/refresh subset of `modelinfo` commands and calls it the only mutation path; the clap help/doc comments do not state the all-sources/required-field semantics truthfully; and no executable test parses documented commands with the real parser or guards the docs against stale claims.

Unclosed findings:

1. `docs/cli-reference.md:6` says `Command list verified against \`eggpool help\` (0.8.3).`; `:33-41` documents `eggpool modelinfo fact set <model id> <key> <value>`, `eggpool modelinfo benchmark set <model id> <name> <score> <source>`, `eggpool modelinfo benchmark clear <model id>` (only the clear-all form), and `eggpool modelinfo hide-benchmarks <source>` (per-source hiding). The real parser has a required positional `<MODEL_ID>` plus flags for facts/benchmarks/hiding, requires `--name --score --source --observed-at` for benchmark set, supports the paired `--name`/`--source` selector for one-row clear, and requires `--hidden <true|false>` on `hide-benchmarks`. The documented commands are not the implemented commands.
2. `docs/deployment.md:1166-1183` repeats the same wrong commands and says `Hiding a benchmark source removes that source's rows from the published pages without deleting them.` The implemented `hide-benchmarks` hides **every** benchmark source for one model, keeps rows, and is reversed with `--hidden false`; there is no per-source hide flag.
3. `architecture/deep-dive-model-info.md` operator-paths section lists `aliases|list|show|refresh|repair` as the CLI and says it is the only mutation path, omitting `fact set`, `benchmark set`, `benchmark clear`, `hide-benchmarks`, and the console facts form.
4. `rust/src/cli.rs:676-790` help/doc comments do not state fact set's at-least-one-field/blank/ existence semantics, benchmark set's required fields, clear's pair-or-all selector and typed error for a lone half, or that hide-benchmarks hides all sources for the model. `rust/src/cli.rs` has no doc comment for `modelinfo refresh` or the `provider-catalog-only` flag.
5. There is no executable drift test that parses the documented `eggpool modelinfo` commands with the real CLI parser and rejects the old positional forms, and no tooling guard that rejects per-source hiding or stale external-refresh claims. The existing `rust/tests/operations_o007.rs` parser/runtime tests exercise the parser code directly and do not read the docs; the frozen 76-command matrix in `tests/fixtures/cli/contract-matrix.json` lists only the older `modelinfo` paths and must not be enlarged or altered for this correction.

Why verification missed them:

- M051 added the commands, handlers, validation, and parser tests, but the CLI reference table and deployment examples were not updated in the same change; the stale 0.8.3 verification note made the table look intentionally current.
- Parser and operations tests checked that the implemented syntax worked; no test parsed the commands printed in the operator docs or asserted the obsolete positional forms fail.
- Hide semantics were tested at the service/CLI handler level for a whole model, but the prose was written as if hiding were per-source and was never contrasted with the service behavior or checked by a documentation guard.
- `architecture/deep-dive-model-info.md` was not updated when M051 added the fact/benchmark/hide commands and the console form, and no guard covered its command list.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 8 (secret-free diagnostics) and 14 (response truthfulness).
- `plans/000-long-term-specification.md#5-performance-posture` — no capacity or performance claim; documentation-only correction with bounded tests.
- `plans/000-long-term-specification.md#6-non-goals` — no external fetch engine, new framework, or replacement storage architecture.
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`.

Applicable ADRs:

- None required: the commands, flags, validation rules, audit behavior, and all-source hide semantics already exist in M051 and accepted ADR-0032/ADR-0036; this milestone corrects documentation/help and adds drift guards without changing a contract or decision.

Primary class: polish

## 1. Objective

Make the model-info command documentation and CLI help exactly match the implemented parser, handlers, and audit semantics, and pin that agreement with an executable docs-to-parser drift test plus a tooling guard. Correct `docs/cli-reference.md`, the Model information CLI block in `docs/deployment.md`, `architecture/deep-dive-model-info.md`'s operator-path list, and truthful clap help text. Add no CLI command, flag, option shape, exit code, output shape, or behavior change; `--provider-catalog-only` behavior belongs to M066 and is documented only when truthful/coordinated.

## 2. Why this milestone is ready

There are no hard dependencies. The `modelinfo` commands, flags, validation, handlers, and help machinery already exist in `rust/src/cli.rs` and `rust/src/runtime.rs`; `eggpool::cli::parse`/`Cli::try_parse_from` are exercised by existing CLI contract tests; the exact semantics are enforced by `operations/model_info_facts.rs` and documented in M051's closure. The docs files are present and the stale rows are localized. M066 is a soft coordination point for the `--provider-catalog-only` runtime behavior; M067 and M068 are soft coordination points for shared `docs/deployment.md` regions. No new ADR, schema, migration, configuration leaf, or command is required.

## 3. Current implementation evidence

- `rust/src/cli.rs:676-790` defines the actual parser: `ModelInfoCommand` has `Aliases { model_id, --source }`, `List { --status }`, `Refresh { --provider-catalog-only }`, `Repair { --limit }`, `Show { model_id }`, `Benchmark` with `Set { model_id, --name, --score, --source, --observed-at, --json }` and `Clear { model_id, --name?, --source?, --json }`, `Fact` with `Set { model_id, --family, --license, --display-name, --operator-note, --json }`, and `HideBenchmarks { model_id, --hidden <true|false> required, --json }`.
- Running the built binary help confirms `hide-benchmarks` requires `--hidden <HIDDEN>`; `benchmark set` requires `--name --score --source --observed-at`; `benchmark clear` accepts optional `--name` and `--source`; `fact set` accepts optional fact flags; `refresh` accepts optional `--provider-catalog-only`; `list` accepts optional `--status`; `aliases` requires `<MODEL_ID>` and optional `--source`; `repair` accepts optional `--limit`; `show` requires `<MODEL_ID>`.
- `rust/src/operations/model_info_facts.rs:156-175` rejects a benchmark clear selector where only one of name/source is present with `InvalidBenchmarkSelector`, clears all rows for `(None, None)`, and clears one matching row for `(Some, Some)`; `:244-338` requires an existing catalog model and at least one fact/visibility update (`EmptyUpdate`), treats blank fields as absent (`non_empty_field`/normalization), writes canonical/override rows, and audits; `:341-357` sets visibility for every benchmark source of the model. `rust/src/server/dashboard/model_facts.rs` exposes the same service to the admin form.
- `rust/src/runtime.rs:1774-1835` adapts the commands and validates `--status` through `operations/operator.rs::validate_model_info_status` (valid values: `fresh`, `partial`, `sparse_new`, `stale`, `conflicting`, `unmatched`); `:1842-1976` handles fact/benchmark/hide mutations; `:1816-1829` currently ignores `--provider-catalog-only` (M066 owns that behavior fix).
- `docs/cli-reference.md:6` carries the stale verification note; `:33-41` contains the wrong fact set, benchmark set/clear, and hide-benchmarks rows. `docs/deployment.md:1166-1183` contains the wrong command block and per-source hide sentence. `architecture/deep-dive-model-info.md` operator-paths section says the CLI is `aliases|list|show|refresh|repair` and the only mutation path.
- Existing tests: `rust/tests/cli_contract.rs` uses `Cli::try_parse_from`; `tests/fixtures/cli/contract-matrix.json` has only six `modelinfo` paths (lines 45-50); `rust/tests/operations_o007.rs:270-306` parses/exercises `modelinfo` commands; `rust/src/runtime.rs:5060-5085` tests mutation output presentation; `tests/tooling/test_model_info_supply.py` pins store/service symbols, not CLI docs.

## 4. Invariants that must not regress

- No CLI command, subcommand, flag name, long-option spelling, positional shape, default, requiredness, output shape, exit code, or runtime handler behavior changes. The frozen 76-command contract matrix is unchanged. `--provider-catalog-only` runtime behavior is implemented only by M066; M069 does not alter it and must not claim it works before M066 lands.
- Every documented `eggpool modelinfo` invocation parses with the real CLI parser and selects the intended subcommand/arguments; the old positional fact/benchmark forms and the old `hide-benchmarks <source>` form do not parse as documented.
- The documented semantics match the service: fact set requires at least one of the fact/visibility fields, the model must already exist in the catalog, blank/absent leaves the existing value unchanged, and writes are audited; benchmark set requires name, score, source, and observed-at; benchmark clear with both name and source clears exactly that row, omitting both clears all rows, and providing only one flag is an error (`InvalidBenchmarkSelector`); hide-benchmarks is per model, hides all benchmark sources for that model, retains rows, is reversible with `--hidden false`, and is audited.
- Documentation states only local/provider-catalog facts and the existing inert external-source notice; it does not promise an external fetch, an engine, a per-source hide flag, a per-source hide model, or a command that does not exist.
- The doc-drift test is executable in the normal Rust test suite and the tooling guard runs in pytest; both fail on a deliberate reintroduction of a stale command/claim. No test weakens or edits the frozen CLI matrix.
- Documentation edits stay truthful about the current state at implementation time; shared `docs/deployment.md` and `architecture/deep-dive-model-info.md` regions are coordinated with M066/M067 so no milestone overwrites another's accepted statement.
- No secret, credential, token, prompt, or raw observation appears in documentation, help text, or test fixtures.

## 5. Scope

### In scope

- Correct `docs/cli-reference.md` model-info rows and stale verification note; replace with a truthful pointer to the parser/help and document every modelinfo command's actual usage/flags/semantics.
- Correct the `docs/deployment.md` Model information command block and per-model all-sources hide paragraph; coordinate surrounding lifecycle/fact-sheet text with M066/M067.
- Correct `architecture/deep-dive-model-info.md` operator-paths command list to include fact/benchmark/hide commands and the console form, removing the false only-mutation-path sentence while retaining accurate ownership/lifecycle prose coordinated with M066/M067.
- Update clap doc comments/help text in `rust/src/cli.rs` for truthful modelinfo command/flag semantics without changing the parser surface; add long-help assertions where practical.
- Add `rust/tests/modelinfo_cli_docs.rs` (or equivalent focused target) that extracts documented `eggpool modelinfo` invocations from the docs, substitutes fixed placeholders, parses with the real CLI parser, and asserts stale forms fail; add `tests/tooling/test_model_info_documentation.py` rejecting stale claims with a deliberate-revert demonstration.
- Update roadmap/registry/closure only when implementation and verification finish.

### Explicitly out of scope

- Any CLI syntax, subcommand, option, default, error code, handler, storage, audit, or output behavior change; implementing `--provider-catalog-only` (M066); any new modelinfo command or status value.
- Any documentation claim about external fetchers, per-source hiding, new public routes/facts/offering, statuses not accepted by the CLI, or unimplemented behavior.
- Model-info lifecycle/config truthfulness (M066), public/member fact publication/limits/console form behavior (M067/M068), and code changes outside CLI help text/tests/docs.
- Editing the frozen `tests/fixtures/cli/contract-matrix.json` or any closed plan/closure.

## 6. Required production changes

**CLI help text only.** In `rust/src/cli.rs`, add/update doc comments on `ModelInfoCommand`, its variants, and nested benchmark/fact commands so `--help` states: fact set requires at least one field, the model must exist, and blank values leave existing values unchanged; benchmark set requires name, score, source, and observed-at; benchmark clear pairs `--name` with `--source` to clear one row or omits both to clear all rows, and a lone flag is refused; hide-benchmarks requires `--hidden <true|false>`, hides or shows all benchmark sources for that model, keeps rows, and can be republished; aliases/list/show/refresh/repair usage is truthful; `--provider-catalog-only` is described as provider-catalog-only refresh behavior coordinated with M066 (do not assert the runtime behavior before M066 is present, or land this sentence with M066). Do not change any field type, `#[arg(...)]` option shape, subcommand, or default; do not add commands to the frozen matrix.

**Documentation truthfulness.** Update the three docs: exact usage lines for `fact set`, `benchmark set`, `benchmark clear`, `hide-benchmarks`, `aliases`, `list`, `refresh`, `repair`, and `show`; include `--json`/global `--config` as applicable; list valid `--status` values exactly as validated; state the 32-benchmark-row-per-model bound and audit behavior where the existing docs state them; describe `hide-benchmarks` as all benchmark sources for one model, rows retained, reversible with `--hidden false`; replace the 0.8.3 verification note with a pointer that syntax follows `rust/src/cli.rs`/installed `--help`; clarify `--provider-catalog-only` only in coordination with M066. In `docs/deployment.md`, edit only the Model information command block and hide/refresh sentences; leave lifecycle/config and fact-sheet paragraphs to M066/M067 and keep their wording intact. In `architecture/deep-dive-model-info.md`, list the complete operator CLI and console form and remove the false only-mutation-path sentence while preserving M066/M067-owned lifecycle/provenance sections.

**Executable drift and guard tests.** Add a Rust test target that reads `docs/cli-reference.md` and `docs/deployment.md` at compile time, extracts documented `eggpool modelinfo` command examples in fenced blocks and backticked table cells, expands documented optional `[...]` groups into omission/inclusion variants, replaces fixed placeholders with concrete safe values (`<model_id>`, `<name>`, `<score>`, `<source>`, `<observed-at>`, `<family>`, `<license>`, `<display-name>`, `<operator-note>`, `<status>`, `<n>`/`<limit>`, `<true|false>`), and parses each with `Cli::try_parse_from` or the public `cli::parse` helper. Assert every documented form parses to the expected subcommand/options; assert the obsolete forms (`fact set <model_id> <key> <value>`, `benchmark set <model_id> <name> <score> <source>` without flags, `hide-benchmarks <source>` without `--hidden`) are rejected. Ensure the extraction is deterministic and fails loudly if a docs block is renamed or no commands are found. Add a Python tooling guard scanning the docs/architecture for the stale verification note, per-source hide claims, old positional usage, and external-refresh claims, and requiring the all-sources/row-retention/republish semantics; demonstrate failure on a deliberate revert. Do not make the guard brittle to harmless prose; anchor on exact obsolete command/claim patterns and required semantic phrases.

## 7. Ordered work packages

### Work package A — Pin the real grammar and semantic rules

Intent: establish the authoritative command forms and behavior from code before rewriting prose.

Required changes:

- Re-read `rust/src/cli.rs`, `operations/model_info_facts.rs`, `operations/operator.rs`, and `runtime.rs` at implementation baseline; capture exact usage, required/optional flags, status values, bounds, and errors. Confirm binary help matches the parser and note M066's `--provider-catalog-only` status.
- Update clap doc comments/help text truthfully without changing options; add focused help assertions if useful.

Acceptance evidence: help text contains the truthful semantics; parser contract tests and the frozen matrix still pass unchanged.

### Work package B — Correct the three docs and add the executable drift test

Intent: make every printed command parse and every semantic sentence match the service.

Required changes:

- Rewrite `docs/cli-reference.md` modelinfo section, `docs/deployment.md` Model information command block/hide paragraph, and `architecture/deep-dive-model-info.md` operator paths with exact commands/semantics and truthful M066 coordination.
- Add the Rust docs-to-parser drift test with extraction, placeholder substitution, optional-group expansion, expected mapping, and obsolete-form rejection; add/extend tooling guard with deliberate-revert proof.

Acceptance evidence: `modelinfo_cli_docs` test passes on corrected docs and fails if an old command is restored; tooling guard passes and fails on a reintroduced per-source/stale claim; old forms rejected by parser assertions; no frozen matrix change.

### Work package C — Final verification and registration

Intent: prove nothing behavioral changed and record the correction truthfully.

Required changes:

- Run focused CLI/model-info tests, full serial workspace suite, both Clippy shapes, no-default check/clippy, Ruff/pyright/tooling pytest, and release-doc validation; update roadmap/registry/closure only when implemented and after commands actually run.
- Coordinate with M066/M067/M068 doc owners so shared paragraphs remain consistent; do not rewrite another milestone's accepted statements.

Acceptance evidence: all named gates pass; docs and closure name only commands actually run; no CLI behavior change.

## 8. Failure, cancellation, restart, contention semantics

Documentation and help text are static and have no runtime state, cancellation, or contention. The drift test reads files at compile time and parses in-process; a missing/unreadable docs file or an unparseable documented command fails the test loudly rather than skipping. The CLI help changes cannot fail a request, restart, cancellation, or concurrent caller; no database, runtime lifecycle, or network path is touched. The tooling guard reads text only and fails closed on a stale claim. A future rename of doc headings/blocks must update the extraction anchor and fail until then rather than silently covering zero examples.

## 9. Compatibility and migration

No migration, schema, storage, configuration, API, route, or runtime behavior change. Command syntax, flag names, requiredness, output, exit codes, audit behavior, and the whole frozen CLI contract matrix remain byte/semantically unchanged; only doc comments/help text and documentation prose/tests change. Docs corrected in place; no data migration. The new Rust test target adds no production dependency. `--provider-catalog-only` behavior and any runtime fix remain M066's ownership; M069 must not ship false behavioral help before M066 has it.

## 10. Required tests

Serial (`--test-threads=1`) Rust targets and tooling:

- New `rust/tests/modelinfo_cli_docs.rs` (or equivalent): extract documented commands from `docs/cli-reference.md` and `docs/deployment.md`, substitute placeholders, expand optional groups, parse via real parser, assert expected subcommand/options for every documented form, assert obsolete positional/`hide-benchmarks <source>` forms fail, and assert the extractor finds commands (no vacuous pass).
- `rust/tests/cli_contract.rs` and frozen matrix: unchanged and passing; verify no option-shape change.
- `rust/tests/operations_o007.rs` / `rust/tests/model_info_facts.rs`: existing command parsing, fact/benchmark/clear/hide semantics, bounds, errors, and audit tests stay passing; add/adjust assertions only if needed to pin documented semantics without changing behavior.
- `tests/tooling/test_model_info_documentation.py`: reject stale 0.8.3 verification note, per-source hiding statements, old positional syntax, and external refresh claims; require all-source/row-retention/republish and completed operator command list; deliberate revert fails and is restored.
- Existing `tests/tooling/test_model_info_supply.py` (symbol pins), `test_retired_configuration_keys.py`, and relevant doc validators stay passing; release-doc validator passes.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test modelinfo_cli_docs --test cli_contract --test operations_o007 --test model_info_facts -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

Do not claim a command in the closure record unless it was actually run.

## 12. Documentation updates

- `docs/cli-reference.md`: replace the stale verification line; update every `modelinfo` command row with exact actual usage and concise truthful semantics; list valid `--status` values and all-source hide/row retention/republish behavior.
- `docs/deployment.md`: replace the wrong Model information command block with the exact commands and correct the hide paragraph to all benchmark sources for one model, rows kept, reversible with `--hidden false`; retain/coordinate surrounding lifecycle/config with M066 and fact-sheet paragraphs with M067.
- `architecture/deep-dive-model-info.md`: list `aliases`, `list`, `show`, `refresh`, `repair`, `fact set`, `benchmark set`, `benchmark clear`, `hide-benchmarks`, and the console facts form as operator paths; remove the false only-mutation-path sentence; coordinate lifecycle/provenance sections with M066/M067.
- `rust/src/cli.rs`: add/update clap doc comments/help for modelinfo commands and flags truthfully; no option changes.
- `plans/subsystems/public-deployment-roadmap.md` and `plans/registry.md`: status/closure when implemented; no closure record is created by this plan.

## 13. Acceptance criteria

- Every command example printed in `docs/cli-reference.md` and the `docs/deployment.md` Model information block parses with the real CLI parser to the intended subcommand and flags/positionals; all old positional fact/benchmark commands and `hide-benchmarks <source>` fail; the literal test extracts at least one command per documented command and fails on empty extraction.
- The docs accurately state: fact set needs at least one field, existing model, blank unchanged, audited; benchmark set requires name/score/source/observed-at; clear pair clears one or omitted pair clears all and one flag errors; hide-benchmarks requires `--hidden` and hides/shows all benchmark sources for one model, keeps rows, is republishable and audited; valid `--status` values match the validator; no external fetch or per-source hide claim remains; 32-row bound matches service.
- `architecture/deep-dive-model-info.md` lists the full operator command set and console form and no longer says the read/refresh subset is the only mutation path.
- Clap help text is truthful and contains no command/flag/default change; `cli_contract`/frozen matrix remain unchanged and passing.
- The tooling guard passes and fails on a deliberate stale/per-source revert; focused and full serial tests, both Clippy profiles, no-default check/clippy, Ruff/pyright/tooling pytest, and release-doc validator pass as recorded.
- `--provider-catalog-only` behavior is not falsely claimed if M066 is not yet present; its wording is coordinated/landed with M066.

## 14. Stop conditions

Stop and report rather than improvise when:

- truthful documentation would require changing a command, flag, positional, default, requiredness, output, exit code, or handler semantics, or implementing `--provider-catalog-only` outside M066;
- the documented command set or help text would require editing or enlarging the frozen 76-command contract matrix;
- testing documented commands would require executing a live database/provider or network instead of the in-process parser;
- a status/flag/behavior in the docs has no CLI validator/handler support and cannot be described truthfully without changing behavior (which is out of scope);
- shared `docs/deployment.md` or `architecture/deep-dive-model-info.md` edits overlap M066/M067/M068 and cannot preserve their accepted statements;
- the drift extractor would silently pass with zero extracted commands or depend on an unstable absolute path.

## 15. Closure evidence required

- The corrected command/help docs diffs and clap help comments (no option changes).
- New drift test results listing documented command coverage and obsolete-form failures; evidence extraction is non-empty and fails on a deliberately restored old command.
- Tooling guard results including the deliberate-revert demonstration; frozen CLI matrix and `cli_contract` unchanged/passing.
- Exact command results for focused/full serial Rust tests, both Clippy profiles, no-default check/clippy, Ruff, pyright, tooling pytest, and release-doc validator; name any command not run.
- Confirmation of no CLI syntax/behavior/output/exit-code change, no `--provider-catalog-only` implementation (owned by M066), no schema/migration/config/public-feature change, and no secret in docs/tests.

## 16. Handoff notes

- Rust tests run serially with `--test-threads=1`; full workspace uses `--workspace --all-targets`.
- Do not change the parser, handlers, required flags, error types, or the frozen `tests/fixtures/cli/contract-matrix.json`; this milestone corrects docs/help and adds guards only.
- Coordinate `--provider-catalog-only` wording with M066: the flag exists at baseline but the runtime ignores it until M066; do not print a false behavior claim. If M069 lands first, keep that behavioral sentence deferred/coordinated and record the sequencing in closure notes.
- Coordinate shared `docs/deployment.md` Model information and `architecture/deep-dive-model-info.md` sections: M066 owns lifecycle/config, M067 owns facts/provenance, M069 owns CLI syntax/help/operator path list, M068 owns discovery/member wording. Edit only your region.
- The docs-to-parser test should use fixed placeholder replacements and handle optional `[...]` groups deterministically; fail if the docs extraction finds no commands. Do not make tests depend on an installed binary path; use the crate's parser API.
- Do not edit closure records or reopen M051; this is a new corrective in public-deployment. Do not stage, commit, or push unless the task asks.
