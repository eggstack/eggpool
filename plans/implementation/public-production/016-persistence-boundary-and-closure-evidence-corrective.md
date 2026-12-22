# Public Production Milestone 16 — Persistence boundary, closure evidence, and changelog corrective

Status: implemented

Repository baseline: `6c6913b8` (branch
`feat/auto-20261217-281a7a49`), schema head v88. This milestone claims no
migration and no schema change; if M015 lands first, v89 is the current head
and M016 neither advances nor edits it.

Corrective pass over:

- `plans/implementation/public-production/001-retire-upstream-redistribution-attestation.md`
- `plans/closure/public-production/001-status.md`
- `plans/implementation/public-production/002-shared-persistence-contract-and-schema-authority.md`
- `plans/closure/public-production/002-status.md`
- `plans/implementation/public-production/003-port-identity-and-control-plane-persistence.md`
- `plans/closure/public-production/003-status.md`
- `plans/implementation/public-production/004-port-money-budget-and-admission-persistence.md`
- `plans/closure/public-production/004-status.md`
- `plans/implementation/public-production/005-port-public-telemetry-health-and-read-model-persistence.md`
- `plans/closure/public-production/005-status.md`
- `plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md`
- `plans/closure/public-production/006-status.md`
- `plans/implementation/public-production/012-public-presentation-milestone-closure.md`
- `plans/closure/public-production/012-status.md`

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-16--persistence-boundary-closure-evidence-and-changelog-corrective`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` —
  raw SQL and drivers stay in the persistence adapter, one schema authority
  owns migrations, public profiles require concrete enabled-account facts, and
  closure evidence states what was actually run.
- `plans/000-long-term-specification.md#4-protocol-and-compatibility` — no
  public request shape, status, or stored vocabulary changes.
- `plans/000-long-term-specification.md#6-non-goals` — no SQL transpiler, no
  second persistence architecture, and no invented test or capacity claim.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`
  — one persistence contract and schema authority; adapters own SQL/driver
  access; the contract is not a second backend or transpiler.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` —
  SQLite keeps one connection, one serialized gate, one worker, and WAL/NORMAL;
  production domains use the backend-neutral SQL facade unchanged.
- Accepted: `plans/adrs/ADR-0041-retire-upstream-redistribution-attestation.md`
  — retirement of `redistribution_approved`, enabled-account prerequisite,
  and operator responsibility for upstream terms.

Primary class: infrastructure

## 1. Objective

Close four evidence and boundary defects left by M001–M006 and M012:

1. `tests/tooling/test_persistence_boundary.py` uses regexes that recognise a
   single quoted SQL literal and a small rusqlite driver vocabulary. It misses
   SQL assembled through raw-string forms, concatenated strings, `concat!`,
   `format!`, or string addition, and it does not detect `tokio_postgres`.
   The guard must detect these forms without weakening its no-allowance
   boundary.
2. `rust/src/runtime.rs::check_config` parses a PostgreSQL URL with
   `tokio_postgres::config::Config` directly, duplicating the database owner.
   It must consume M013's one validation interface and import/parse no driver.
3. `architecture/deep-dive-database.md` describes the typed contract as the
   domain-port execution boundary and says every check-then-mutate operation is
   one typed atomic command. Production domains actually issue SQL through
   `rust/src/db/sql.rs::Connection` closures under `db/domains/`; the typed
   contract/catalog is a separate port, test, and execution-metadata layer.
   The architecture text must state that truthfully without erasing what the
   contract does own.
4. M012's closure record claims the full isolated serial workspace suite had
   `0 ignored`, while the repository contains ignored manual and subprocess
   tests. M016 records the corrected evidence in a new closure record rather
   than rewriting M012. It also corrects only the `[Unreleased]` M001
   changelog bullet, which still describes `redistribution_approved` as an
   active attestation requirement.

M016 changes no schema, migration, route, configuration leaf, dependency,
public figure, or runtime behavior. Its only production-code change is the
`check_config` call-site refactor to the M013 validation owner.

## 2. Why this milestone is ready

M001–M006 and M012 are closed, ADR-0042/0038/0041 are accepted, the
persistence-boundary allowance is already empty, and there is no hard
dependency. M013 owns the PostgreSQL validation interface consumed by
`check_config`; M016 must not create a second parser. M015 is a soft schema
head dependency for the closure evidence (v88 now, v89 if M015 lands first),
and M013 changes the ignored-test inventory that the corrective record must
capture. Those are verification-ordering facts, not design blockers. M017 is
blocked on an unrelated cap plan.

### Why earlier verification missed it

- `tests/tooling/test_persistence_boundary.py:16-35` matches SQL only through
  a single ordinary quote and a narrow keyword regex; `DRIVER` at `:35`
  includes `rusqlite` and `tokio_rusqlite` only. `_scan_text` at `:48-57`
  counts matches rather than analysing Rust literal/macro composition, so
  `concat!("SELECT ", "* FROM users")`, a formatted/concatenated query, or
  `tokio_postgres::Config` parse is invisible. Its self-tests at `:95-104`
  use only one ordinary literal and `tokio_rusqlite`, so the blind spots are
  not exercised.
- `rust/src/runtime.rs:3212-3255` uses
  `value.trim().parse::<tokio_postgres::config::Config>()` directly. The
  guard does not include `tokio_postgres`, so the duplicate owner passes the
  boundary test; the `check-config` tests cover URL syntax/empty/missing env
  values, not the shared owner or driver-import prohibition.
- `architecture/deep-dive-database.md:5-8` says domains issue SQL through
  `sql.rs`, but `:18-32` calls `db/contract/` the persistence boundary used
  by the domain ports; `:64-79` and `:117-126` repeat that every
  check-then-mutate action is one typed command and that the contract suite
  covers the ports. The final implementation kept `db/contract/sqlite.rs` as
  a typed/SQLite/test-oriented slice while production domains use
  `db/domains/*` SQL closures through `db/sql.rs::Connection`; the doc was
  never reconciled after the port.
- `plans/closure/public-production/012-status.md:143-145` claims `2,199
  passed, 0 failed, 0 ignored` for the full isolated serial workspace
  suite. At the cited baseline, `rust/tests/embeddings_api.rs:381` and
  `rust/tests/dashboard_ttft_qualification.rs:290` are intentionally
  ignored manual tests, and `rust/tests/persistence_contract.rs:2913` and
  `rust/tests/postgres_concurrency.rs:233` are ignored subprocess workers.
  No guard compared the closure's stated count with the actual test output,
  and M013 will add more explicitly ignored PostgreSQL tests.
- `CHANGELOG.md:516-528` under `[Unreleased]` still says an operator must
  attest redistribution and describes `redistribution_approved` as an active
  prerequisite/exclusion. `plans/closure/public-production/001-status.md` and
  `rust/src/config.rs:144-153` say the key is retired and tolerated/ignored
  until its stated removal release. M001's closure checked the config/code
  behavior but did not reconcile the `[Unreleased]` changelog text.

## 3. Current implementation evidence

At `6c6913b8`:

- `tests/tooling/test_persistence_boundary.py:16-35,48-69` scans `rust/src`
  excluding `db/` for quoted SQL and `rusqlite`/`tokio_rusqlite` driver lines;
  `ALLOWED_UNPORTED` at `:37-41` is empty and the ported-module sentinels
  run at `:107-180`. The scanner's single-literal assumptions and missing
  `tokio_postgres` token are the gap.
- `rust/src/runtime.rs:3212-3255` reads the database URL environment variable,
  rejects empty/missing/non-Unicode, and parses the value with
  `tokio_postgres::config::Config`; it never calls a `db/` validation owner.
- `rust/src/db/sql.rs:1-15,197-215` is the backend-neutral `sql::Connection`
  facade used by production domain modules; it owns dialect adaptation and is
  not a SQL transpiler. `rust/src/db/contract/sqlite.rs:1-136` implements
  the typed contract/suite over SQLite and `rust/tests/persistence_contract.rs`
  checks the operation catalog. `architecture/deep-dive-database.md:18-32,64-79,117-128`
  currently states a broader domain-port execution boundary than that
  implementation.
- `plans/closure/public-production/012-status.md:143-145` is the historical
  count claim; `rust/tests/embeddings_api.rs:381` and
  `rust/tests/dashboard_ttft_qualification.rs:290` carry intentionally
  ignored manual tests, while `rust/tests/persistence_contract.rs:2913` and
  `rust/tests/postgres_concurrency.rs:233` are ignored subprocess workers.
  M013's explicit ignored annotations will change the count again.
- `CHANGELOG.md:516-528` under `[Unreleased]` retains the stale active
  attestation description. `rust/src/config.rs:144-153` says the retired key
  is tolerated for 0.9.0 and rejected from 0.9.1; `rust/Cargo.toml:3` is the
  current package version; `plans/closure/public-production/001-status.md`
  records the retired field and enabled-account prerequisite.

## 4. Invariants that must not regress

- The persistence boundary remains: no domain/application module outside
  `rust/src/db/` may embed raw SQL or import a database driver. The guard's
  allowance stays empty, the existing ported-module sentinels stay, and no
  new allowlist entry, line-count tolerance, or suppression is introduced.
- The boundary scanner must detect ordinary and raw string SQL, multiline
  SQL, `concat!`, `format!`, string addition, and driver imports/fully
  qualified `rusqlite`/`tokio_rusqlite`/`tokio_postgres` use, while not
  treating comments, identifiers, or unrelated strings as SQL. It must not
  require production code to use a new macro or second SQL abstraction.
- `runtime.rs::check_config` consumes the M013 `db/` validation interface
  and imports/parses no PostgreSQL driver. Its output remains secret-free:
  no URL, user, password, host address, or raw env value; env-not-set,
  empty, and non-Unicode behavior remains clear; valid/unsafe URL behavior
  matches `Database::open`.
- Architecture documentation states both layers truthfully: production
  domains execute backend-neutral SQL through `db/sql.rs::Connection` under
  `db/domains/`; `db/contract/` owns the typed operation catalog, ports,
  reusable contract suite, and execution metadata. It does not claim the
  typed contract is the only production execution path or that every domain
  repository call is a typed operation.
- M012's closure record remains byte-identical. The new M016 closure records
  the actual ignored counts and the original mismatch without claiming the
  historical record passed as written. No test is removed, un-ignored, or
  suppressed to make a count look better.
- Default and explicitly ignored test runs are distinguished. A default
  serial run reports intentional manual/worker ignored tests in its ignored
  count; an explicit PostgreSQL `--ignored` run uses a disposable URL, the
  M013 helper filter, and its own selected pass/fail/ignored counts. A
  missing URL is not a green PostgreSQL run.
- `CHANGELOG.md` changes only the `[Unreleased]` M001 bullet. Released
  sections, other unreleased entries, and historical closure claims are not
  rewritten. The bullet says the attestation is retired, the key is tolerated
  and ignored rather than required, the enabled-account prerequisite and
  operator responsibility are the actual conditions, and no attestation is
  configured or tested.
- No schema, migration, schema manifest version, configuration leaf, route,
  response field, dependency, runtime/ceiling, or public figure changes.
  Strict Clippy remains `-D warnings`; Rust tests run serially.

## 5. Scope

### In scope

- `tests/tooling/test_persistence_boundary.py`: token/composition-aware SQL
  scanning, `tokio_postgres` driver detection, and negative self-tests for
  raw/concatenated/formatted/added SQL and driver use, while preserving the
  empty allowance and existing module sentinels.
- `rust/src/runtime.rs::check_config`: replace the direct PostgreSQL URL
  parse with a call to M013's `db/` validation interface; no runtime driver
  import. Focused `check-config` tests and the boundary guard.
- `architecture/deep-dive-database.md` and any architecture index line
  that repeats the typed-contract-as-only-production-boundary claim; correct
  the description of `sql::Connection`, `db/contract/`, `OperationSpec`, and
  the adapter ownership.
- Future `plans/closure/public-production/016-status.md`: corrective record
  for M012's ignored-count mismatch and M001's changelog wording; no edit to
  M012/M001 closures.
- `CHANGELOG.md` `[Unreleased]` M001 bullet only; no released section.
- Roadmap/registry/plan status updates and closure citation coverage for the
  new M016 closure record.

### Explicitly out of scope

- Rewriting `plans/closure/public-production/012-status.md`,
  `plans/closure/public-production/001-status.md`, any other historical
  closure record, or any released changelog section.
- Removing or changing intentionally manual ignored tests, changing
  PostgreSQL test gating, or adding/altering M013's `--ignored` helper list
  (M016 consumes its results).
- Implementing M013's validation/startup/locking/clock work, M014's
  leadership/finalization/personal-upstream work, M015's settlement/replay/
  hold-expiry migrations, or M017's capacity permits.
- Refactoring production domain SQL into typed repository calls merely to
  match the old architecture wording; the documentation is corrected to the
  actual accepted boundary instead.
- Schema, migration, manifest version, route, configuration, dependency, or
  runtime behavior changes beyond the check_config call-site refactor.

## 6. Required production changes

**Hardened persistence-boundary guard.** In
`tests/tooling/test_persistence_boundary.py`:

- Replace the single-regex literal match with a small comment- and Rust-
  literal-aware scanner. It must recognise ordinary/byte/raw string literals
  with hash delimiters, multiline literals, char literals, and line/block
  comments; scan string contents for SQL statement verbs and SQL indicators.
- Collect SQL assembled through `concat!`, `format!`, adjacent macro
  arguments, and string addition (including a literal prefix/suffix split
  across those forms), so a query cannot evade detection by splitting the
  `SELECT`/`INSERT`/`UPDATE`/`DELETE` text across literals.
- Detect `rusqlite`, `tokio_rusqlite`, `tokio_postgres`, and direct
  `postgres` driver crate paths/imports outside `rust/src/db/`; including
  fully qualified use such as `tokio_postgres::config::Config` without a
  `use` line.
- Keep `ALLOWED_UNPORTED` empty and keep the existing M003/M004/M005
  ported-module sentinels. Do not add an allowlist or line-count allowance.
- Extend the guard's self-tests to deliberately reject a raw string query,
  a multiline query, `concat!`/`format!`/string-added SQL, and a
  `tokio_postgres` parse/import, while accepting comments and non-SQL
  strings. The test must fail if the scanner regresses.

**Runtime validation owner.** In `rust/src/runtime.rs::check_config`:

- Call the PostgreSQL URL/configuration validation interface owned by
  `rust/src/db/postgres.rs` and introduced by M013. Remove the direct
  `parse::<tokio_postgres::config::Config>()` and any driver import from
  `runtime.rs`; do not add a second validation function or duplicate the
  TLS rule.
- Keep the existing `database.backend == postgres` gate, `url_env` lookup,
  missing/empty/non-Unicode diagnostics, and `EXIT_VALIDATION` mapping.
  Pass the URL string (or the env name, if M013's owner owns the env
  lookup) through the one owner interface and map its typed secret-free
  error. Never print the URL or credential.
- Keep `Database::open` and `check-config` on the same validation owner so
  their accept/refuse decisions match. Update focused tests for a valid URL,
  unsafe TCP mode, empty/missing/non-Unicode env, and redacted output.
  The boundary guard must fail if `tokio_postgres` returns to `runtime.rs`.

**Truthful architecture description.** Update
`architecture/deep-dive-database.md` (and any architecture index sentence
that repeats the claim):

- Describe production domain persistence as the backend-neutral
  `rust/src/db/sql.rs::Connection` facade over `db/domains/*` SQL closures;
  the SQLite/PostgreSQL adapters own dialect, placeholders, row decoding,
  and driver access. It is not a SQL transpiler.
- Describe `rust/src/db/contract/` as the typed operation catalog, port,
  adapter/test contract, `OperationSpec` locking/concurrency declaration,
  and reusable contract suite. After M013, execution metadata is consumed by
  the checked production command path, but the typed contract is not a
  wrapper around every production SQL closure and is not the only domain-
  port execution boundary.
- Replace the claim that every check-then-mutate action is automatically one
  typed command with the actual invariant: a production check-then-mutate
  command is atomic in the database under its declared lock/constraint, the
  catalog records that mechanism, and the checked transaction path (M013)
  enforces the declaration. Do not claim a second repository implementation.
- Update the boundary-guard description to include the hardened scanner and
  keep the schema/migration wording consistent with the current head (v88,
  or v89 after M015) without changing any schema fact.

**M012 ignored-count corrective record.** Do not edit
`plans/closure/public-production/012-status.md`. Create a future
`plans/closure/public-production/016-status.md` that:

- records the M012 claim at `:143-145` (`2,199 passed, 0 failed, 0
  ignored`) and the known ignored tests at the cited baseline, naming the
  manual Ollama embedding test, the manual dashboard query-plan test, and the
  persistence/concurrency subprocess workers;
- records the actual current default serial workspace counts after M013/M015
  land, including the ignored count, and the separate explicitly ignored
  PostgreSQL run counts with a disposable `EGGPOOL_TEST_POSTGRES_URL` and
  M013's exact helper filter;
- distinguishes a default-suite ignored count from a PostgreSQL selected-run
  count and from intentionally manual tests excluded from that job;
- states that no test was removed, un-ignored, or suppressed to produce a
  count, and that the M012 closure remains historical and unchanged;
- adds the M016 record to the closure-citation guard's covered list when it
  exists, and passes the closure-record shape/citation/result/vocabulary
  checks.

**M001 changelog correction.** Edit only the `[Unreleased]` bullet in
`CHANGELOG.md` currently at `:516-528`. Replace the active-attestation
wording with: the operator-public prerequisite is at least one enabled
upstream account; `redistribution_approved` is retired, tolerated as an
ignored configuration fact for the stated 0.9.0 release and rejected from
0.9.1, never an attestation/eligibility requirement; upstream terms
compliance remains the operator's responsibility. Do not change any released
section, other unreleased bullet, or historical M001 closure record.

## 7. Ordered work packages

### Work package A — Harden the boundary scanner and self-tests (tooling)

Intent: a domain module cannot embed SQL or a driver under a raw, split, or
formatted spelling and still pass the guard.

Required changes: token/composition-aware scanner, driver token coverage,
negative self-tests, empty allowance/ported-module sentinels preserved.

Acceptance evidence: each deliberate evasion fails with the expected file;
comments/non-SQL strings do not false-positive; the real workspace scan is
empty; the new self-test fails on a deliberate scanner regression.

### Work package B — Move check_config to the db validation owner (runtime/tests)

Intent: `check-config` and startup make the same secret-free PostgreSQL
configuration decision through one owner.

Required changes: call M013's `db/postgres.rs` validation interface, remove
runtime `tokio_postgres` parse/import, focused tests and boundary guard.

Acceptance evidence: unsafe TCP validation is refused identically by startup
and check-config; valid/Unix-socket/missing/empty/non-Unicode cases keep
their expected result; no URL/credential echo; boundary scan catches any
reintroduced driver token.

### Work package C — Correct the persistence architecture description (docs)

Intent: architecture states what production domains actually use and what
the typed contract owns, without inventing a second boundary.

Required changes: `architecture/deep-dive-database.md` and repeated index
wording; align schema/manifest version wording with M015 if present; keep
M013's enforced-contract/UTC statements.

Acceptance evidence: a reader can distinguish `sql::Connection` production
closures from the typed contract/catalog/test suite and `OperationSpec`
execution metadata; no claim of an unimplemented wrapper or transpiler;
all links/release-doc checks pass.

### Work package D — Record the M012 correction and fix the M001 changelog (evidence/docs)

Intent: the historical M012 count mismatch and stale M001 wording are
corrected without rewriting history or hiding ignored tests.

Required changes: future `016-status.md` with actual default and explicit
PostgreSQL counts/known manual ignored tests; `[Unreleased]` M001 bullet;
closure guard coverage.

Acceptance evidence: M012 closure bytes unchanged; the new record names the
original mismatch and actual commands/results with environment scope; no
test suppression; the changelog bullet matches ADR-0041/M001 closure and no
released section changes.

### Work package E — Roadmap, registry, and closure (planning)

Intent: the control surface records the corrective and its evidence.

Required changes: roadmap/registry status updates for M016; closure record
created only after A–D and required verification pass.

Acceptance evidence: plan/roadmap/registry agree; closure citation guard
passes; focused, serial, tooling, and release-doc commands pass; no
historical closure rewritten.

## 8. Failure, cancellation, restart, contention semantics

- The hardened scanner is a tooling assertion: a deliberate offender or
  scanner regression fails the tooling suite; it adds no runtime path,
  retry, task, lease, or stored state. Comments and non-SQL literals must
  not fail the workspace scan.
- `check_config` validation failure returns the existing validation exit
  and refuses startup; there is no pool/connection or fallback. A failed or
  missing URL cannot become a local SQLite decision. `Database::open` and
  check-config use the same owner, so restart and command behavior match.
- The architecture/changelog edits are documentation only; they change no
  cancellation, restart, contention, or failure behavior. The future closure
  evidence is a record of commands, not a runtime state machine.
- A test-count correction never changes a test's execution semantics; it
  reports default versus explicit `--ignored` runs honestly. Missing
  `EGGPOOL_TEST_POSTGRES_URL` under an explicit PostgreSQL selection fails
  (M013), not skips.
- No fixed sleeps, yield-count loops, or secret material appear in the new
  tests or evidence. Rust tests remain serial; cancellation/restart
  semantics remain with the existing owners.

## 9. Compatibility and migration

No schema change, migration, manifest version bump, checksum, configuration
leaf, route, request/response shape, status code, dependency, or runtime
ceiling change. If M015 has landed first, this plan observes the v89 schema
head and leaves its `0089`/`090` migration and indexes untouched.

`check_config` keeps its existing configuration key, env-variable name,
validation exit, and secret-free output; it delegates URL/TLS validation to
the same owner as `Database::open`. Existing valid SQLite/local and safe
PostgreSQL configurations remain valid; unsafe TCP configurations are
refused by M013's shared rule, not by a new M016 rule.

Historical closure records, released changelog sections, and applied
migrations are immutable. The M016 closure is additive evidence about the
actual ignored counts and the M012 mismatch; it does not rewrite M012's
claim.

## 10. Required tests

- `tests/tooling/test_persistence_boundary.py`: existing real workspace scan
  stays empty; existing ported-module sentinels stay; new self-tests reject
  raw-string SQL, multiline SQL, `concat!`/`format!`, string addition, and
  `tokio_postgres` import/fully-qualified use; comments/unrelated strings
  remain accepted.
- `runtime.rs::check_config` focused tests: valid PostgreSQL URL accepted;
  unsafe TCP mode refused through the shared owner; missing/empty/non-Unicode
  env behavior unchanged; no URL/user/password/host in diagnostics; `Database`
  open and check-config agree; boundary guard reports no driver in runtime.
- `tests/tooling/test_closure_record_citations.py` and closure vocabulary/
  shape guards: the new `016-status.md` is covered when created; M012's
  historical record remains valid and unmodified; the record states real
  results/severity and no open corrective.
- `uv run python scripts/validate_release_docs.py` for release-doc/link
  integrity where applicable; `CHANGELOG.md` check confirms only the
  `[Unreleased]` M001 bullet changed and released sections are untouched.
- Focused `cargo test` for the check-config path plus the full serial
  workspace suite with `--test-threads=1`; strict Clippy default/no-default;
  ruff/pyright/pytest tooling suite. The closure records actual default
  pass/fail/ignored counts and separate explicit PostgreSQL counts rather
  than claiming a universal zero-ignored run.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/test_persistence_boundary.py tests/tooling/test_closure_record_citations.py tests/tooling/test_plan_status_consistency.py tests/tooling/test_milestone_identifiers.py tests/tooling/test_plan_bundle_vocabulary.py -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
git diff --check
```

Record the default suite's pass/fail/ignored counts verbatim. If an explicit
PostgreSQL run is needed for the corrective record, use a disposable
`EGGPOOL_TEST_POSTGRES_URL` and M013's `--ignored --test-threads=1` helper-
filtered commands; record that result separately from the default suite and
never claim hosted-CI execution.

## 12. Documentation updates

- `architecture/deep-dive-database.md` — production `sql::Connection`/
  `db/domains` boundary versus typed contract/catalog/test suite and
  `OperationSpec` execution metadata; hardened boundary guard; current schema
  head wording consistent with M015.
- `architecture/overview.md` — any repeated module-map sentence that calls
  the typed contract the only domain production boundary.
- `CHANGELOG.md` — only the `[Unreleased]` M001 bullet corrected to the
  retired/tolerated-ignored key, enabled-account prerequisite, and operator
  responsibility; no released section.
- `plans/closure/public-production/012-status.md` — read-only historical
  evidence; never edited. The new `016-status.md` carries the correction.
- `plans/subsystems/public-production-roadmap.md` and `plans/registry.md` —
  M016 status/closure updates.
- `plans/closure/public-production/016-status.md` — new corrective closure
  record with actual counts and commands.

## 13. Acceptance criteria

- The boundary guard detects raw/multiline/`concat!`/`format!`/string-added
  SQL and `tokio_postgres`/driver use outside `rust/src/db/`, rejects each
  deliberate evasion, leaves `ALLOWED_UNPORTED` empty and existing sentinels
  intact, and does not false-positive on comments or non-SQL strings.
- `runtime.rs::check_config` calls M013's `db/` validation interface,
  imports/parses no PostgreSQL driver, keeps secret-free diagnostics and
  existing env/exit behavior, and agrees with `Database::open`.
- Architecture text truthfully distinguishes production `sql::Connection`
  closures from the typed operation contract/catalog/test suite and records
  M013's enforced metadata without claiming an unimplemented wrapper.
- The new M016 closure records M012's ignored-count mismatch and the actual
  default and explicit PostgreSQL counts/known manual tests; M012's closure
  is byte-identical; no test was suppressed.
- The `[Unreleased]` M001 changelog bullet describes retirement, tolerated-
  and-ignored status, the enabled-account prerequisite, and operator
  responsibility; no released section changed.
- Focused, full serial, strict Clippy, no-default, tooling, closure-citation,
  and release-doc checks pass; no schema/migration/route/config/dependency
  change; no M009 promotion.

## 14. Stop conditions

Stop and report rather than improvise when: a real domain module still needs
SQL/driver access outside `db/` and the fix would require a production
refactor beyond the guard; `check_config` cannot consume M013's interface
without duplicating the parser or changing public diagnostics; correcting
architecture truth would require changing actual production behavior; the
M012 correction would require rewriting its closure or suppressing tests;
the actual ignored counts cannot be measured because the test environment is
unavailable (record the gap rather than inventing numbers); the changelog
change would touch a released section; or the work expands into M013/M014/
M015/M017 implementation or a schema/migration change.

## 15. Closure evidence required

The closure record must contain: boundary-scanner self-test results for every
new evasion and the real scan; `check-config`/`Database::open` agreement,
redaction, and driver-boundary results; architecture diff showing the actual
boundary; M012's unchanged closure and the new corrective record naming the
original claim/known ignored tests; actual default serial pass/fail/ignored
counts and separate explicit PostgreSQL selected-run counts with URL/helper
scope; changelog diff limited to `[Unreleased]` M001; focused/full serial/
strict Clippy/no-default/tooling/closure-citation/release-doc command
results; and the statement that no schema, migration, public shape, or
historical closure changed.

## 16. Handoff notes

- M013 owns the PostgreSQL validation interface and its TLS rule; consume
  it in `check_config` and never add a second parser.
- M013 owns the explicit ignored PostgreSQL test annotations and helper
  filter; the M016 closure records their actual counts rather than changing
  or suppressing them.
- M015 may advance the schema head to v89; M016 does not modify its
  migration, manifest, checksum, or indexes.
- M012's closure is historical evidence and is never rewritten; the new
  `016-status.md` records the correction. Read M012 in place and cite the
  mismatch precisely.
- The boundary guard remains hermetic and no-allowance; do not add a
  suppression to make a real offender pass.
- Rust tests run with `--test-threads=1`; strict Clippy is `-D warnings`; no
  secrets, URLs, prompts, or raw bodies enter plans, logs, or closure records.
- Plan status, roadmap section 12, and registry move together; one commit
  carries one registry status change. M009 remains blocked.
