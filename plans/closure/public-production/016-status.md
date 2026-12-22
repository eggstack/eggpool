# Public Production Milestone 016 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/016-persistence-boundary-and-closure-evidence-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-16--persistence-boundary-closure-evidence-and-changelog-corrective`

Repository baseline reviewed: `6c6913b8` (branch `feat-auto-20261217-281a7a49`), schema head v88 in the plan; the corrective tree includes M015's paired v89 migration, which this milestone observes and neither advances nor edits.

Implementation commits or pull requests:

- Working-tree change set against `6c6913b8` — M016 implementation and this closure record land together in one corrective commit; no separate implementation commit precedes this record.

## 1. Executive finding

Milestone 016 is closed. The persistence-boundary scanner now detects raw-string and raw-byte SQL, multiline SQL, `concat!`, `format!`, string addition, and `tokio_postgres`/driver crate paths and imports without weakening the empty allowance or the existing ported-module sentinels. A deliberate regression of the scanner's `INSERT` detection fails the self-test, and the restored scanner reports no real workspace violation. `runtime.rs::check_config` consumes the database owner's shared PostgreSQL URL/TLS validation interface and imports or parses no driver; its secret-free missing/empty/non-Unicode and unsafe-TCP behavior matches `Database::open`. Architecture documentation now distinguishes the production `db/sql.rs::Connection`/`db/domains` boundary from the typed `db/contract` port, catalog, and test suite. M012's historical closure remained byte-identical while this record states the actual default ignored count and the mismatch. The `[Unreleased]` M001 changelog bullet now says the attestation is retired, `redistribution_approved` is tolerated and ignored for 0.9.0 and rejected from 0.9.1, the enabled-account prerequisite is the actual condition, and the operator remains responsible for upstream terms.

No schema, migration, schema manifest version, configuration leaf, route, request/response shape, status code, dependency, or runtime/transport ceiling changed. M015's v89 migration and indexes are untouched; released changelog sections and historical closure records are unchanged; public-production M009 and M017 remain blocked as recorded.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The persistence-boundary scanner detects raw-string, raw-byte, multiline, `concat!`, `format!`, and string-added SQL plus `tokio_postgres`/driver crate paths and imports, while comments, identifiers, and unrelated strings remain accepted; allowance stays empty and sentinels stay | `tests/tooling/test_persistence_boundary.py:17`, `tests/tooling/test_persistence_boundary.py:443`, `tests/tooling/test_persistence_boundary.py:461`, `tests/tooling/test_persistence_boundary.py:477`, `tests/tooling/test_persistence_boundary.py:492`, `tests/tooling/test_persistence_boundary.py:540`, `tests/tooling/test_persistence_boundary.py:573`, `tests/tooling/test_persistence_boundary.py:587`, `tests/tooling/test_persistence_boundary.py:633` | pass | The self-tests accept every new spelling, reject comments/non-SQL strings, exclude test-only modules, and keep the real workspace scan clean; a deliberate `INSERT` scanner regression failed the self-test and was restored. |
| `runtime.rs::check_config` consumes M013's one database validation owner, imports or parses no PostgreSQL driver, preserves missing/empty/non-Unicode behavior, and emits no URL, user, password, host, or raw env value | `rust/src/runtime.rs:3212`, `rust/src/runtime.rs:3221`, `rust/tests/postgres_configuration.rs:66`, `rust/tests/postgres_configuration.rs:135` | pass | `check_config_refuses_tcp_plaintext_modes_and_accepts_unix_socket_disable` pass; valid PostgreSQL URL agreement with `Database::open` is unchanged. |
| Architecture documentation states both layers truthfully: production domains execute backend-neutral SQL through `db/sql.rs::Connection` under `db/domains/`; `db/contract/` owns the typed operation catalog, ports, contract suite, and execution metadata; the typed contract is not described as the only production execution path | `architecture/deep-dive-database.md:30-36`, `architecture/deep-dive-database.md:48-64`, `architecture/deep-dive-database.md:79-87`, `architecture/deep-dive-database.md:105`, `architecture/deep-dive-database.md:117-121`, `architecture/overview.md:399-411` | pass | The corrected text keeps M013's `OperationSpec` locking metadata and shared UTC-bound facts and M015's v89 migration description intact. |
| M012's closure record remains byte-identical and M016 states the actual ignored count and the original mismatch without claiming M012 passed as written | `plans/closure/public-production/012-status.md:58`, `plans/closure/public-production/012-status.md:144`, Section 4 below | pass | M012 recorded 2,199 passed, 0 failed, 0 ignored; the corrective tree's default serial run reported 2,202 passed, 0 failed, 49 ignored across 137 binaries. The 49 ignored consist of 45 PostgreSQL-URL-gated tests, one subprocess-only URL-policy helper, one schema-manifest regeneration helper, one manual dashboard TTFT qualification test, and one Ollama live-embedding test. |
| The `[Unreleased]` M001 changelog bullet states the retired attestation, tolerated-and-ignored `redistribution_approved` for 0.9.0 and rejection from 0.9.1, the enabled-account prerequisite, and operator responsibility; released sections stay unchanged | `CHANGELOG.md:517-522`, `rust/src/config.rs:144-153`, `plans/closure/public-production/001-status.md:1` | pass | M013 and M015 also add their own `[Unreleased]` operator-visible entries in the same shared change set; no released section was edited. |
| No schema, migration, schema manifest version, configuration leaf, route, request/response shape, status code, dependency, or runtime/transport ceiling changed; M015's v89 migration and indexes are untouched | `rust/assets/db/migrations/0089_payment_replay_account_scope.sql:1`, `rust/assets/db/postgres/090_payment_replay_account_scope.sql:1` | pass | M016 adds no migration or schema change and reports M015's v89 head accurately. |
| The persistence boundary allowance stays empty and no production domain outside `db/` embeds raw SQL or imports a database driver; no suppression or tolerance is introduced | `tests/tooling/test_persistence_boundary.py:17`, `tests/tooling/test_persistence_boundary.py:633` | pass | The guard's allowance remains empty and the existing ported-module sentinels remain; the real workspace scan reports no offender. |
| Focused, default/no-default strict Clippy, isolated serial workspace, selected PostgreSQL, schema-generation, tooling, closure-guard, release-document, and whitespace gates pass | Section 4 below; `tests/tooling/test_closure_record_citations.py:1-26`, `scripts/validate_release_docs.py:1` | pass | Full default suite: 2,202 passed, 0 failed, 49 ignored across 137 binaries; tooling suite: 638 passed, 1 skipped; release-document validation passed over 7 documents. |

## 3. Production implementation evidence

- `tests/tooling/test_persistence_boundary.py` now tokenizes and composes Rust string forms before matching SQL, so raw strings, raw byte strings, multiline strings, `concat!`, `format!`, and string addition are detected. It detects `tokio_postgres` and other database-driver crate paths and imports, excludes comments, identifiers, unrelated strings, and test-only modules, and keeps the allowance empty and the ported-module sentinels intact.
- `rust/src/runtime.rs::check_config` calls the database owner's shared validation interface instead of parsing with `tokio_postgres::config::Config`; the runtime module imports no driver. Its missing/empty/non-Unicode, secret-free, valid-TCP-TLS, TCP-refusal, and Unix-socket behavior agrees with `Database::open`.
- `architecture/deep-dive-database.md` and `architecture/overview.md` now state that production domains execute backend-neutral SQL through `db/sql.rs::Connection` under `db/domains/`, while `db/contract/` owns the typed operation catalog, ports, reusable contract suite, and execution metadata. They preserve M013's enforced `OperationSpec` locking metadata and shared UTC helper, and M015's v89 schema facts.
- `CHANGELOG.md` corrects only the `[Unreleased]` M001 bullet for the retired attestation and retained key behavior. `plans/closure/public-production/012-status.md` was read, not edited; this record carries the actual ignored-count correction.
- `tests/tooling/test_closure_record_citations.py` covers this record so the shape, citation, result/severity vocabulary, unresolved-finding, and open-corrective-plan checks apply to it. The scanner's negative self-tests and driver-path self-tests are part of the repository tooling suite.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-full.XXXX)
XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run pytest tests/tooling/test_persistence_boundary.py tests/tooling/test_closure_record_citations.py tests/tooling/test_plan_status_consistency.py tests/tooling/test_milestone_identifiers.py tests/tooling/test_plan_bundle_vocabulary.py -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
git diff --exit-code 6c6913b8 -- plans/closure/public-production/012-status.md
```

Selected PostgreSQL commands used a fresh disposable local PostgreSQL 17.12 database through `EGGPOOL_TEST_POSTGRES_URL`; the URL is omitted because it is environment-only:

```bash
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --ignored --test-threads=1 --skip postgres_migrations_case_worker --skip postgres_migrations_case_cleanup
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_configuration -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --ignored --test-threads=1 --skip postgres_schema_manifest_case_worker --skip postgres_schema_manifest_case_cleanup
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --ignored --test-threads=1 --skip postgres_contract_case_worker
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
```

The scanner-regression probe deliberately removed the `INSERT\s+INTO` alternative from `SQL_STATEMENT` and ran the focused self-test:

```bash
uv run pytest tests/tooling/test_persistence_boundary.py -q --tb=line -k 'detects_raw_multiline_and_composed_sql'
```

### Results

- Formatting, strict Clippy in both profiles, and the no-default check and Clippy: exit 0.
- Isolated serial workspace suite: 137 test binaries; 2,202 passed, 0 failed, 49 ignored. The ignored set is 45 PostgreSQL-URL-gated tests, one subprocess-only URL-policy helper, one schema-manifest asset regeneration helper, one manual dashboard qualification test, and one Ollama live-embedding test.
- Focused type/config runs: `check_config_refuses_tcp_plaintext_modes_and_accepts_unix_socket_disable` passes; the runtime boundary guard reports no driver use; the scanner's real workspace scan reports no SQL or driver offender outside `db/`.
- Selected PostgreSQL runs: `postgres_migrations` 7 passed and 3 filtered; `postgres_configuration` 3 passed; `schema_manifest_postgres` 2 passed and 2 filtered; `postgres_concurrency` 11 passed and 1 filtered; `persistence_contract` 1 passed and 12 filtered; full ignored `multi_instance` 14 passed and 0 failed. PostgreSQL evidence is from disposable local PostgreSQL 17.12 only.
- Deliberate scanner regression: 1 failed, 14 deselected; the failure was at `tests/tooling/test_persistence_boundary.py:471` for the byte-string fixture `pub fn query() { let _ = b"INSERT INTO accounts VALUES (1)"; }`. The `INSERT\s+INTO` alternative was restored to the single line at `tests/tooling/test_persistence_boundary.py:19`; the full tooling suite then passed.
- M012 correction: `git diff --exit-code 6c6913b8 -- plans/closure/public-production/012-status.md` exited 0, proving the historical closure is byte-identical. The default ignored count observed in this corrective tree is 49, not the 0 M012 recorded; no test was removed, un-ignored, or suppressed to make the count look better.
- Tooling and docs: `ruff format --check` reported 125 files already formatted; `ruff check` passed; `pyright scripts/` reported 0 errors; `validate_release_docs.py` passed over 7 documents; the full tooling suite passed 638 tests with 1 skipped; the closure-citation guard covers this record; `git diff --check` exited 0.
- Environment scope: PostgreSQL evidence is from the selected disposable local runs only; no hosted-CI or representative-Linux hardware result is claimed.

## 5. Invariant review

- The persistence boundary remains: no production domain/application module outside `rust/src/db/` embeds raw SQL or imports a database driver. The guard's allowance stays empty, the existing ported-module sentinels stay, and no new allowlist entry, line-count tolerance, or suppression exists.
- The scanner detects ordinary and raw string SQL, multiline SQL, `concat!`, `format!`, string addition, and `rusqlite`/`tokio_rusqlite`/`tokio_postgres` imports and fully qualified use, while comments, identifiers, and unrelated strings remain accepted. No production code is required to adopt a new macro or second SQL abstraction.
- `runtime.rs::check_config` consumes M013's `db/` validation owner and imports or parses no PostgreSQL driver. Its output remains secret-free: no URL, user, password, host, or raw env value; env-not-set, empty, and non-Unicode behavior remains clear; valid and unsafe URL behavior matches `Database::open`.
- Architecture documentation states both layers truthfully: production domains execute backend-neutral SQL through `db/sql.rs::Connection` under `db/domains/`; `db/contract/` owns the typed operation catalog, ports, reusable contract suite, and execution metadata. It does not claim the typed contract is the only production path or every repository call is a typed operation.
- M012's closure record remains byte-identical. This record states the actual ignored counts and the original mismatch without claiming M012 passed as written. No test is removed, un-ignored, or suppressed to improve a count. Default and explicitly ignored runs are distinguished; a missing URL under an explicit PostgreSQL selection fails rather than succeeds.
- `CHANGELOG.md` changes only the `[Unreleased]` M001 bullet for this milestone; M013 and M015 add their own `[Unreleased]` entries in the shared change set. Released sections, other released claims, and historical closure claims are not rewritten.
- No schema, migration, schema manifest version, configuration leaf, route, request/response shape, status code, dependency, runtime/transport ceiling, or public figure changed by M016. M015's v89 migration and indexes are observed but untouched. Strict Clippy remains `-D warnings`; Rust tests run serially with `--test-threads=1`.

## 6. Failure and recovery review

- The hardened scanner is a tooling assertion and adds no runtime path, retry, task, lease, or stored state. A deliberate offender or scanner regression fails the tooling suite. The real workspace scan remains clean, and comments or non-SQL literals do not fail it.
- `check_config` validation failure returns the existing validation exit and refuses startup; there is no pool, connection, or SQLite fallback. Missing, empty, or non-Unicode environment behavior remains unchanged. A failed validation cannot become a local SQLite decision, so restart and command behavior match `Database::open`.
- The architecture and changelog edits are documentation only and change no cancellation, restart, contention, or failure behavior. This closure record records commands rather than introducing a runtime state machine.
- The test-count correction never changes test execution semantics. It reports default versus explicit `--ignored` runs honestly. A missing `EGGPOOL_TEST_POSTGRES_URL` under an explicit selection fails, as M013's missing-URL probe shows.
- No fixed sleeps, yield-count loops, or secret material appear in the new tests or evidence. Cancellation and restart semantics remain with their existing owners.

## 7. Migration and compatibility review

M016 adds no schema change, migration, manifest version bump, checksum, configuration leaf, route, request/response shape, status code, dependency, or runtime ceiling change. M015's v89 head, SQLite `0089`, PostgreSQL `090`, schema manifest, checksum ledgers, and indexes remain untouched. `0075`, `0076`, `087`, `088`, and `089` remain immutable history.

`check_config` keeps its existing configuration key, environment-variable name, validation exit, and secret-free output; it delegates URL/TLS validation to the same owner as `Database::open`. Existing valid SQLite/local and safe PostgreSQL configurations remain valid; unsafe TCP configurations are refused by M013's shared rule, not by a new M016 rule. Historical closure records, released changelog sections, and applied migrations are immutable. M012's record remains byte-identical and this record carries the correction about its ignored count.

## 8. Security review

- The hardened persistence boundary prevents a production module outside `db/` from embedding SQL or importing a database driver through raw strings, concatenation, formatting, macros, or fully qualified driver paths. The allowance remains empty and no suppression was added.
- `check_config` emits no URL, user, password, host, credential, or raw environment value. It refuses unsafe TCP plaintext modes through the shared validation owner and accepts Unix-socket `sslmode=disable` only where valid. The existing Rustls provider and WebPKI roots remain.
- No new authentication path, public route, privilege, configuration leaf, stored secret, token, prompt, raw body, or response field was added. The changelog and architecture changes are documentation only and secret-free.
- Scanner and runtime tests use synthetic fixtures and disposable local PostgreSQL where needed; no secret, URL, prompt, raw body, or provider content enters a plan, log, closure record, or diagnostic. The M012 correction states counts and test classes without exposing any secret or connection detail.
- The type boundary review does not widen data access or change authorization, CSRF, admin fences, or public disclosure behavior.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` states the actual production `db/sql.rs::Connection`/`db/domains` boundary and the typed `db/contract` port/catalog/test-suite layer, records the hardened boundary guard, and preserves M013's `OperationSpec` locking metadata and UTC helper plus M015's v89 schema facts.
- `architecture/overview.md` removes the repeated claim that the typed contract is the only domain production boundary and points to the database deep dive for the distinction.
- `CHANGELOG.md` corrects only the `[Unreleased]` M001 bullet: the attestation is retired, `redistribution_approved` is tolerated and ignored for 0.9.0 and rejected from 0.9.1, the enabled-account prerequisite is the actual condition, and operators remain responsible for upstream terms. No released section changed.
- `plans/closure/public-production/012-status.md` remains read-only historical evidence; this record states the actual ignored counts and the mismatch. `plans/subsystems/public-production-roadmap.md` and `plans/registry.md` mark M016 implemented and closed through this record.
- `tests/tooling/test_closure_record_citations.py` covers this record and the other new corrective records so the closure-template vocabulary, citation resolution, outside-repository, unresolved-finding, and open-corrective-plan checks remain enforced.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The hosted GitHub Actions workflow and hosted PostgreSQL runner were not executed in this local session; PostgreSQL evidence comes from disposable local PostgreSQL 17.12 runs. | A hosted-runner-specific failure in the scanner, workflow, or selected PostgreSQL helper filters would not be observed locally. | Run the workflow on a hosted PostgreSQL runner when available; the local selected runs and tooling guard remain the evidence for this closure. |

No critical, high, or medium finding is open. M012's historical ignored-count statement remains in its immutable record by design; this record supplies the correction rather than rewriting it.

## 11. Roadmap disposition

Milestone closed. M012's historical closure remains closed and immutable, with this record carrying the corrected ignored-count evidence. Public-production M009 remains blocked on representative Linux hardware and PostgreSQL service evidence, and public-production M017 remains blocked on `routing-policy-capacity` M003 closure. No legacy qualification or capacity-promise claim was added.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/implementation/public-production/016-persistence-boundary-and-closure-evidence-corrective.md` status `ready` → `implemented`.
- `plans/subsystems/public-production-roadmap.md` section 12 row `public-production M016` status `closed` with this record linked.
- `plans/registry.md` Public production active row, dependency-ready row, and recently-closed table record M016 implemented and closed through `plans/closure/public-production/016-status.md`.
- `tests/tooling/test_closure_record_citations.py` includes this record so the shape, citation, vocabulary, unresolved-finding, and open-corrective-plan checks cover it.
