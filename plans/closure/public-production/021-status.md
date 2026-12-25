# Public Production Milestone 021 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/021-postgresql-shared-sql-read-path-compatibility-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-21--postgresql-shared-sql-read-path-compatibility-corrective`

Repository baseline reviewed: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `d61f67aed6958c85000dbabf0c2b41be1279fa72` — shared-SQL portability corrections across the DB domain reads and SQLite-only test query, new SQLite/PostgreSQL read-compatibility regression target, static portability guard and its tests, PostgreSQL gating/CI registration, documentation, planning updates, and this closure record land together; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 021 is closed. Real PostgreSQL execution exposed two shared-SQL forms that SQLite accepted and PostgreSQL rejected: bare boolean arithmetic inside `SUM(...)` aggregates, and nullable filter parameters left untyped in `?N IS NULL` predicates. The shared domain SQL in `billing_delivery.rs`, `dashboard.rs`, `personal_upstream.rs`, `models.rs`, `ping.rs`, `operator.rs`, and the SQLite-only test query in `connection.rs` now uses portable `SUM(CASE WHEN ... THEN 1 ELSE 0 END)` expressions and `CAST(?N AS TEXT)` bindings while preserving the same query results and filters. A new executable regression target, `rust/tests/postgres_read_compatibility.rs`, runs the same read scenarios on SQLite in the normal serial suite and on PostgreSQL through an isolated disposable schema with its worker subprocess, and `tests/tooling/test_postgres_sql_portability.py` guards the two dialect forms statically; the PostgreSQL CI job and gating test register the target. No schema, migration, manifest, configuration leaf, protocol, route, public status, dependency, runtime flavour, transport ceiling, or domain semantics changed. The historical `public-production` M006/M007 closure records remain immutable; this corrective records the defects they missed and the regression guards that close them.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Bare boolean aggregates are replaced with portable conditional sums in every affected shared query | `rust/src/db/domains/billing_delivery.rs`, `rust/src/db/domains/dashboard.rs`, `rust/src/db/connection.rs`, `tests/tooling/test_postgres_sql_portability.py` | pass | Delivery pending/delivered/failed counts and all observability cache/segmentation/compression/volatile/cache-read counts use `SUM(CASE WHEN ... THEN 1 ELSE 0 END)`; the SQLite-only test query is updated too; the static guard scans all `rust/src/db/**/*.rs` and rejects bare boolean aggregates while accepting the portable form. |
| Untyped nullable filter parameters are typed for PostgreSQL without changing filter behavior | `rust/src/db/domains/billing_delivery.rs`, `rust/src/db/domains/dashboard.rs`, `rust/src/db/domains/personal_upstream.rs`, `rust/src/db/domains/models.rs`, `rust/src/db/domains/ping.rs`, `rust/src/db/domains/operator.rs`, `tests/tooling/test_postgres_sql_portability.py` | pass | Export validation/date ranges, account/model time-series filters, personal-upstream binding filters, model provider filters, ping provider filters, model-info status/alias source filters, request repair-cost provider/since filters, and nullable equality predicates use `CAST(?N AS TEXT)`; the guard rejects untyped `?N IS NULL`/`?N IS NOT NULL` predicates in shared DB sources. |
| Executable SQLite and PostgreSQL regression tests exercise the previously failing read paths | `rust/tests/postgres_read_compatibility.rs`, `tests/tooling/test_postgres_test_gating.py`, `.github/workflows/ci.yml` | pass | `sqlite_read_paths_match_nullable_filters_and_aggregates` runs in the normal serial suite; `postgres_read_paths_match_sqlite_semantics` runs the same seeded scenes against PostgreSQL in an isolated schema through `postgres_read_compat_case_worker` and compares delivery counts, settlements, export ranges, observability stats, timeseries/grouped filters, transcoding summary, dashboard load, model/ping/binding/model-info/alias filters, and repair-cost scans; the gating test and CI job invoke the parent with `--ignored --test-threads=1 --skip postgres_read_compat_case_worker`, and the worker uses exact child args. |
| Local PostgreSQL 17.12 execution and representative-host PostgreSQL 16.16 compatibility pass | Section 4 below; `tests/tooling/test_postgres_test_gating.py` | pass | `EGGPOOL_TEST_POSTGRES_URL` was supplied only through the environment for a disposable local PostgreSQL database; the PostgreSQL read-compatibility target passed; the representative-host matrix PostgreSQL single/multi cells passed disposition and correctness audits on the final binary, with raw degradation recorded in the M009 evidence and closure. |
| Static portability guard catches both defect classes and is covered by negative tests | `tests/tooling/test_postgres_sql_portability.py` | pass | The guard derives boolean columns from the frozen PostgreSQL baseline, rejects `SUM(<boolean predicate>)` and `SUM(<boolean column>)`, rejects untyped nullable parameters, and includes deliberate-regression tests that fail when either form is reintroduced. |
| No schema, migration, configuration, protocol, route, runtime, ceiling, or domain-behavior change | `git diff` against `d61f67aed6958c85000dbabf0c2b41be1279fa72` | pass | Changes are confined to shared read SQL, the SQLite-only test query, the new Rust regression target, the new Python guard, gating/CI registration, tooling tests, docs, and planning records; schema head remains v90/v91 and no dependency or configuration leaf changed. |
| Focused, full Rust, tooling, documentation, and diff gates pass | Section 4 below | pass | Format, strict Clippy, no-default check/Clippy, focused tooling checks, local PostgreSQL read-compatibility run, and the full serial workspace/tooling suites were executed; Section 4 records exact commands and counts. |
| Documentation, plan, closure, roadmap, registry, and guard agree | `architecture/deep-dive-database.md`, `AGENTS.md`, `docs/deployment.md`, `plans/registry.md`, `plans/subsystems/public-production-roadmap.md`, `tests/tooling/test_closure_record_citations.py` | pass | Architecture and deployment docs state the portable shared-SQL rules and verification boundary; the plan declares `implemented`; the roadmap adds the M021 body/row; registry records closure; this record is registered in the citation guard. |

## 3. Production implementation evidence

- `rust/src/db/domains/billing_delivery.rs`: `delivery_counts()` uses conditional aggregate sums; export range validation and date-range predicates cast nullable text parameters and pass them through `julianday(CAST(...))` consistently on both backends.
- `rust/src/db/domains/dashboard.rs`: `observability_stats()` replaces every bare boolean aggregate with `SUM(CASE WHEN ... THEN 1 ELSE 0 END)`; account/model time-series and grouped time-series filters cast nullable filters to text.
- `rust/src/db/domains/personal_upstream.rs`, `models.rs`, `ping.rs`, and `operator.rs`: nullable provider/user/status/source/since filters use typed `CAST(?N AS TEXT)` predicates; the frozen SQL semantics and ordered projections remain unchanged.
- `rust/src/db/connection.rs`: the SQLite-only model-info observation test query uses the portable conditional sum form, so the static guard needs no exception.
- `rust/tests/postgres_read_compatibility.rs`: adds the shared seed/scene exerciser, the always-run SQLite test, the ignored PostgreSQL parent that creates and drops an isolated schema and launches the worker subprocess, and the exact ignored worker; it uses no fixed sleeps and relies on bounded database/fixture state.
- `tests/tooling/test_postgres_sql_portability.py`: adds the static dialect guard and negative regression tests; `tests/tooling/test_postgres_test_gating.py` and `.github/workflows/ci.yml` register the new PostgreSQL parent/worker and CI invocation.
- Documentation and planning updates: `architecture/deep-dive-database.md`, `AGENTS.md`, and `docs/deployment.md` describe the portable shared-SQL rules, guard, and verification boundary; the M021 plan, roadmap, registry, and citation guard record the milestone.

Not implemented by this milestone: schema/index or query-plan changes, performance tuning, new capacity or latency claims, a SQL transpiler or duplicated backend query, or any runtime/ceiling decision. Those remain outside this compatibility corrective.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-local-postgresql-url> cargo test --manifest-path rust/Cargo.toml --test postgres_read_compatibility -- --ignored --test-threads=1 --skip postgres_read_compat_case_worker
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/test_qualification_public_scale.py tests/tooling/test_postgres_sql_portability.py tests/tooling/test_postgres_test_gating.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- `cargo fmt --all -- --check`: pass.
- `cargo clippy --workspace --all-targets -- -D warnings`: pass.
- `cargo check --workspace --all-targets --no-default-features` and no-default Clippy: pass.
- Focused tooling checks (`ruff format --check`, `ruff check`, `pyright scripts/`) passed with 0 pyright errors/warnings; focused qualification/portability/gating tooling tests: 72 passed.
- Local PostgreSQL 17.12 read-compatibility regression (disposable database, URL only through `EGGPOOL_TEST_POSTGRES_URL`): 1 passed, 0 failed, 2 filtered helpers, 0.32 s; no credential or DSN is stored. The related local PostgreSQL concurrency parent run passed 12 tests with 1 filtered helper in 3.63 s. Full serial Rust workspace suite: 139 test binaries `ok`, aggregate 2,234 passed, 0 failed, 61 ignored; full tooling suite: 686 passed, 1 skipped; `uv run python scripts/validate_release_docs.py`: pass; `git diff --check`: pass.

## 5. Invariant review

- **One shared SQL implementation:** the fixes change the single shared domain statements and add no transpiler, backend-specific duplicate query, compatibility function, schema object, or migration.
- **Result semantics preserved:** boolean predicates become case sums over the same rows, and typed nullable filters preserve null/all/filter selection; the SQLite and PostgreSQL paths run the same seeded read scenes and compare results.
- **Backend boundary intact:** only `rust/src/db/` adapters and domain modules contain SQL; no driver import or raw SQL escapes the persistence boundary.
- **No runtime or transport change:** configuration, routes, public status codes, admission, routing, finalization, capacity, and ceilings are untouched.
- **Secret-free verification:** the PostgreSQL URL is supplied only through `EGGPOOL_TEST_POSTGRES_URL` in the parent environment; disposable schemas are isolated and dropped; no DSN, credential, prompt, body, endpoint, or account secret appears in reports, docs, or this record.
- **No fixed sleeps:** the new Rust regression relies on migrations, fixture seed, and synchronous read assertions; the new Python guard is deterministic source analysis.

## 6. Failure and recovery review

- **PostgreSQL prepare/execution failure:** the new regression target fails at the worker assertion with captured stdout/stderr when any affected query is rejected or returns divergent results; the parent drops its disposable schema in all normal completion paths.
- **Missing PostgreSQL URL:** the ignored parent panics with a clear message when `EGGPOOL_TEST_POSTGRES_URL` is unset/empty, and the worker refuses a missing scoped variable; normal serial runs skip only the ignored PostgreSQL parent.
- **Guard regression:** deliberate mutation tests in `test_postgres_sql_portability.py` fail the serial tooling suite if a bare boolean aggregate or untyped nullable filter is reintroduced.
- **Database isolation and contention:** the PostgreSQL parent creates a unique disposable schema, runs the worker through a scoped search path, and drops the schema afterwards; it does not modify shared tables or rely on persisted state.
- **Rollback:** reverting the SQL changes and tests restores prior behavior without schema or data migration.

## 7. Migration and compatibility review

No schema migration, baseline, checksum, manifest, configuration leaf, route, protocol, dependency, or public status changed; SQLite head v90 and PostgreSQL head v91 remain. The SQLite test-only query changes to the same portable aggregate form, so no guard exception or backend branch is needed. Existing query result ordering and filters remain; the new report/test registration is additive in tooling and CI. Rollback removes only the SQL portability changes and regression/tooling additions with no persistent-data consequence.

## 8. Security review

- No authentication, authorization, public route, CSRF, audit, or disclosure behavior changed.
- The new PostgreSQL test reads its connection URL only from `EGGPOOL_TEST_POSTGRES_URL` or the parent-scoped worker environment variable; no URL, credential, token, or DSN is printed or stored in docs/artifacts.
- The static guard scans source files only; it is non-shipping tooling and adds no runtime parser or per-request work.
- The new SQL bindings use explicit text casts on caller-supplied nullable filter values; matching, ordering, and parameterization remain unchanged, and no query string concatenation of caller values was introduced.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` records the two PostgreSQL portability rules, the static guard, the `postgres_read_compatibility` target, and the CI/gating boundary.
- `AGENTS.md` shared-persistence guidance states the portable aggregate and nullable-filter conventions.
- `docs/deployment.md` records the PostgreSQL shared read-SQL verification boundary.
- `plans/implementation/public-production/021-postgresql-shared-sql-read-path-compatibility-corrective.md` is `implemented`; the roadmap adds the M021 body/status row and corrective references; `plans/registry.md` records the closure; `tests/tooling/test_closure_record_citations.py` registers this record.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The corrective covers the shared read-path SQL forms exposed on PostgreSQL and the affected domain reads; it does not change indexes, query plans, schema, or performance characteristics. | Query performance and serving capacity are not established by this correctness pass. | Keep performance and envelope claims with `public-production` M009 and re-evaluate plans/indexes only under a separate evidence-backed scope. |
| low | Executable verification used local PostgreSQL 17.12 and representative-host PostgreSQL 16.16; other PostgreSQL versions or deployment settings are not directly exercised here. | A future backend version could introduce a different dialect/permission behavior. | Keep the CI PostgreSQL job and gating tests active for supported versions; treat a new version failure as a new corrective finding. |

No critical, high, or medium finding is open, and no corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. The shared read SQL now executes on both SQLite and PostgreSQL with executable and static regression coverage; the historical `public-production` M006/M007 closure records remain unchanged, and the envelope qualification is recorded through the closed `public-production` M009 evidence and closure.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/021-postgresql-shared-sql-read-path-compatibility-corrective.md` is registered with status `implemented`.
- `plans/subsystems/public-production-roadmap.md` adds the M021 body, dependency/risk/completion updates, and the M021 closed status row.
- `plans/registry.md` Public production active row and implemented-plan table record M021 implemented and closed through `plans/closure/public-production/021-status.md`.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
