# Public Production Milestone 21 — PostgreSQL shared-SQL read-path compatibility corrective

Status: implemented

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-21--postgresql-shared-sql-read-path-compatibility-corrective`
- `plans/subsystems/public-production-roadmap.md#milestone-6--postgresql-backend-for-single-node-public-deployments`
- `plans/subsystems/public-production-roadmap.md#milestone-7--multi-instance-public-serving-over-postgresql`

Corrective references:

- `plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md` and `plans/closure/public-production/006-status.md`
- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md` and `plans/closure/public-production/007-status.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariant 4 keeps SQLite's local gate and behavior unchanged; invariant 14 keeps billing settlement evidence authoritative.
- `plans/000-long-term-specification.md#5-performance-posture` — no capacity claim is made from this correctness pass.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — one shared persistence contract and schema authority must execute on both SQLite and PostgreSQL without a SQL transpiler or duplicated domain rules.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite's local topology is unchanged.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — the shared database serves single- and multi-instance public deployments.

Primary class: invariant

## 1. Objective

Correct the shared domain read SQL that PostgreSQL rejects while SQLite accepts, so the same persistence operations execute on both backends without changing schema, migrations, configuration, routes, protocol, runtime flavor, transport ceilings, or domain behavior. Add executable PostgreSQL regression coverage for the affected read paths and a static guard so the two defect classes cannot return.

## 2. Why this milestone is ready

`public-production` M006 and M007 are closed through their original closure records, and `public-production` M020 has observed the M008 Linux paced-stream convergence condition. Representative Linux hardware and PostgreSQL are available through the operator-supplied host. This corrective pass resolves defects found during M009 matrix preflight; no hard dependency is open. It does not reopen M006 or M007: those closure records stay immutable and this new plan records the corrective findings and regression guards.

## 3. Current implementation evidence

Real PostgreSQL execution of the operator and member surfaces exposed two shared-SQL compatibility classes. SQLite accepts both; PostgreSQL rejects them at prepare or execution time.

- **Bare boolean aggregates.** PostgreSQL has no `SUM(boolean)`.
  - `rust/src/db/domains/billing_delivery.rs:275-286` `delivery_counts()` uses `SUM(state = 'pending')`, `SUM(state = 'delivered')`, and `SUM(state = 'failed')`. PostgreSQL returns `function sum(boolean) does not exist`, so the console billing page returns 503 (`rust/src/server/dashboard/billing.rs:205`, `rust/src/server/health.rs:515`).
  - `rust/src/db/domains/dashboard.rs:641` `observability_stats()` uses bare boolean aggregates for cache, segmentation, and compression status plus `SUM(cache_read_tokens>0)`. PostgreSQL rejects those expressions; the runtime/cache console projection cannot read them.
  - `rust/src/db/connection.rs:5103` contains the same pattern in a SQLite-only test query; the guard should see no exception.
- **Untyped nullable filter parameters.** PostgreSQL cannot infer a parameter type in a bare `?N IS NULL` predicate.
  - `rust/src/db/domains/personal_upstream.rs:322-345` `list_bindings()` uses `WHERE (?1 IS NULL OR user_id = ?1)`; PostgreSQL fails prepare with `could not determine data type of parameter $1`, so the member `/users` page returns 503.
  - The same pattern exists in `rust/src/db/domains/dashboard.rs:521-522` and `:599-600` (account/model time-series filters), `rust/src/db/domains/models.rs:48-51` (provider filter), `rust/src/db/domains/ping.rs:68-71` (provider filter), `rust/src/db/domains/operator.rs:278` (status filter), `:427` (alias source filter), `:657` (provider/since filters), and `rust/src/db/domains/billing_delivery.rs:363-365` and `:385-386` (export date-range validation and filtering).
- A local PostgreSQL 17.12 probe and the representative-host PostgreSQL 16.16 smoke both fail `/admin/billing` and `/users`; a monkeypatched billing response on the host let the rest of the SQLite-shaped smoke proceed and confirmed the member `/users` 503. A `PREPARE` check against PostgreSQL 17 confirmed the failing parameter predicates and that explicit `CAST(?N AS TEXT)` variants prepare.

### Why the original verification missed these findings

The M006/M007 PostgreSQL suites validate the shared schema, migration authority, representative contract cases, concurrency invariants, and the operation-spec catalog; `rust/tests/persistence_contract.rs` `OwnedOperationContracts` checks operation metadata rather than executing every domain read statement against PostgreSQL. The M019 functional-only smoke started each topology and polled startup/health boundaries; it did not enter the billing, member, dashboard, list, or export read paths, and `/api/stats/runtime` does not call `observability_stats`, while the health status path discards the `delivery_counts` error. Because SQLite accepts both constructs, only executing the shared SQL on a real PostgreSQL connection exposes the mismatch.

## 4. Invariants that must not regress

- One shared persistence contract and one SQL implementation serve SQLite and PostgreSQL; no SQL transpiler, automatic query rewriter, duplicated PostgreSQL query, or new domain rule is introduced.
- SQLite results and behavior stay identical, including the one connection/gate/worker, WAL/NORMAL, migrations, and schema head. PostgreSQL migration history and schema remain unchanged.
- No schema, migration, manifest, checksum, configuration leaf, route, HTTP status, protocol, header, dependency, runtime flavor, transport ceiling, admission default, billing rule, or coordination behavior changes.
- Diagnostics and reports remain bounded and secret-free; no database URL, credential, token, prompt, body, raw endpoint, or provider payload is recorded in tests, docs, or evidence.
- Historical closure records and accepted ADRs remain immutable; M008's closure record keeps its written disposition and is recorded closed in the roadmap only after M020 observes its condition.
- Qualification evidence remains sanitized; a functional or local test does not become representative-hardware qualification evidence.

## 5. Scope

### In scope

- Rewrite the affected boolean aggregates as portable `SUM(CASE WHEN <condition> THEN 1 ELSE 0 END)` expressions with unchanged SQLite and PostgreSQL results.
- Type the affected nullable filter parameters explicitly with `CAST(?N AS TEXT)` so both SQLite and PostgreSQL resolve the parameter and preserve null/non-null filter semantics.
- Add a PostgreSQL-backed read-path regression target with a matching SQLite path, seed data for each affected domain read, and assertions for null and non-null filters plus aggregate counts.
- Add a static tooling guard against bare boolean `SUM(...)` and uncast `?N IS NULL` / `?N IS NOT NULL` predicates in `rust/src/db/**/*.rs`, with self-tests for the allowed and refused forms, and run the new PostgreSQL test in the existing CI PostgreSQL job.
- Fix any additional shared SQL read-path portability defect exposed by the new regression target or the real PostgreSQL matrix execution within this same narrow class.
- Update database architecture/deployment documentation, the roadmap, registry, closure citation guard, and closure record.

### Explicitly out of scope

- Any schema migration, new table/column/index/check/trigger, manifest change, or data conversion.
- Any runtime, transport ceiling, configuration default, admission, billing, routing, coordination, protocol, route, public disclosure, or dependency change.
- Any PostgreSQL server extension, custom C function, or new compatibility function not already in the generated v87 baseline.
- Rewriting SQLite-only maintenance or test-only queries beyond making the one flagged test query portable.
- Claiming representative-hardware M009 envelope evidence in this milestone.

## 6. Required production changes

- `rust/src/db/domains/billing_delivery.rs`: make `delivery_counts` aggregate portable `CASE WHEN` counts; cast nullable date-range validation and export filter parameters to text in `export_jsonl_range`.
- `rust/src/db/domains/dashboard.rs`: make every bare boolean aggregate in `observability_stats` portable; cast nullable account/model filter parameters in `timeseries_json` and `grouped_timeseries_json`.
- `rust/src/db/domains/personal_upstream.rs`: cast the optional user-id parameter in `list_bindings`.
- `rust/src/db/domains/models.rs`: cast the optional provider-id parameter in `ModelRepository::list`.
- `rust/src/db/domains/ping.rs`: cast the optional provider-id parameter in `PingRepository::recent`.
- `rust/src/db/domains/operator.rs`: cast nullable status, source, provider-search, and since parameters in `list_model_info`, `list_aliases`, and `repair_cost_rows`.
- `rust/src/db/connection.rs`: make the SQLite-only observation-retirement test query portable so the guard needs no exception.
- `rust/tests/postgres_read_compatibility.rs`: add the SQLite and PostgreSQL read-path regression target.
- `tests/tooling/test_postgres_sql_portability.py`: add the static SQL portability guard and focused tests.
- `.github/workflows/ci.yml`: add the ignored PostgreSQL read-compatibility target to the PostgreSQL job.
- `docs/deployment.md`, `architecture/deep-dive-database.md`, and `AGENTS.md` as needed: document the shared SQL portability rule and its verification.

No other production file should need modification. If a real PostgreSQL run shows another read-path query of the same portability class, add the minimal SQL/parameter fix, extend the regression target, and record it in the closure evidence rather than widening scope.

## 7. Ordered work packages

### Work package A — Portable shared read SQL

Intent: make the affected shared reads execute identically on SQLite and PostgreSQL without changing schema or behavior.

Required changes: the seven DB-domain files above; preserve parameter numbering and result shapes; use explicit casts only on nullable text parameters.

Acceptance evidence: the new SQLite regression passes; the new PostgreSQL regression passes on local PostgreSQL 17 and the deadpool PostgreSQL 16.16 release binary; existing SQLite tests and domain queries return unchanged results.

### Work package B — Executable regression coverage and static guard

Intent: prevent compilation/startup-only verification from missing another dialect rejection.

Required changes: new read-path integration target covering empty and seeded aggregates, null and non-null filters, export range validation and filtering, model/ping/alias/list queries, operator repair reads, and dashboard projections on both SQLite and PostgreSQL; static tooling guard with self-tests; CI PostgreSQL step.

Acceptance evidence: SQLite test runs in the ordinary workspace suite; ignored PostgreSQL test runs in the PostgreSQL CI job and locally with `EGGPOOL_TEST_POSTGRES_URL`; tooling tests fail on synthetic bare boolean `SUM` and uncast nullable parameters and pass on the repository.

### Work package C — Verification and evidence integration

Intent: verify the fix through the normal gates and unblock representative-hardware qualification.

Required changes: run focused and full Rust/tooling/documentation gates; rebuild the deadpool release binary; rerun the M020 paced-stream reproduction with the final binary and execute the M009 matrix against real PostgreSQL; record exact commands and results in closures.

Acceptance evidence: the PostgreSQL single/multi matrix cells no longer fail with SQL dialect or parameter-inference errors; M021 closure records local and representative-host evidence separately and truthfully.

### Work package D — Documentation, planning records, and closure

Intent: record the corrective pass without reopening historical closures.

Required changes: database architecture and deployment notes; M021 closure record; M020 and M021 roadmap/registry updates; M008 roadmap closure through M020; M009 plan/closure updates after matrix execution; closure citation guard registration; final consistency checks.

Acceptance evidence: all documentation/tooling gates pass and every status/closure link is consistent.

## 8. Failure, cancellation, restart, contention semantics

These are read-only queries; the fixes do not alter transaction, lease, cancellation, retry, finalization, or contention behavior. A read that fails still fails closed with the existing backend error path and no silent fallback to SQLite. The SQL rewrites preserve row locking and snapshot semantics; casts apply only to nullable filter values. Test synchronization uses bounded observable database/fixture state and no fixed sleeps.

## 9. Compatibility and migration

- No schema or migration change; SQLite head stays v90 and PostgreSQL head stays v91.
- `SUM(CASE WHEN condition THEN 1 ELSE 0 END)` returns the same integer count as SQLite's boolean sum on both backends, including zero on an empty table through `COALESCE(..., 0)`.
- `CAST(?N AS TEXT)` preserves bound null for null checks and bound text for equality, range, and LIKE comparisons; it changes no stored value or filter semantics. All affected parameters are nullable text values.
- No API, config, protocol, CLI, public output, or persisted-format compatibility change; existing clients and operators see corrected PostgreSQL pages and commands, with SQLite behavior unchanged.

## 10. Required tests

- `rust/tests/postgres_read_compatibility.rs`:
  - SQLite non-ignored test seeding each affected table and exercising empty-table counts, null and non-null filters, aggregate counts, and export-range validation.
  - Ignored PostgreSQL test that creates a disposable schema, applies migrations, runs the same seeded read-path assertions, and cleans the schema.
  - Focused read paths: `billing::delivery::{delivery_counts, list_settlements, unbillable_request_count, export_jsonl, export_jsonl_range}`, `DashboardRepository::{observability_stats, timeseries_json, grouped_timeseries_json, transcoding_summary, load}`, `personal_upstream::list_bindings`, `ModelRepository::list`, `PingRepository::recent`, `operations::operator::{list_model_info, list_aliases, repair_costs}`.
- `tests/tooling/test_postgres_sql_portability.py`:
  - Current repository passes with no exception allowlist.
  - Bare boolean `SUM(column = 'x')`, `SUM(column > 0)`, and equivalent `OR` expressions fail.
  - Uncast `?1 IS NULL` and `?2 IS NOT NULL` fail; `CAST(?1 AS TEXT) IS NULL` passes.
- Existing focused tests: `cargo test --manifest-path rust/Cargo.toml --test postgres_read_compatibility -- --test-threads=1` (SQLite path), ignored PostgreSQL path with `EGGPOOL_TEST_POSTGRES_URL`, plus full serial workspace suite, no-default check/clippy, tooling tests, release-doc validation, and `git diff --check`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_read_compatibility -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=... cargo test --manifest-path rust/Cargo.toml --test postgres_read_compatibility -- --ignored --test-threads=1 --skip postgres_read_compat_case_worker
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

The PostgreSQL command records the variable name only; no URL or credential is written into a plan, closure, command log, or evidence file. Host/CI-specific environment values stay outside repository artifacts.

## 12. Documentation updates

- `architecture/deep-dive-database.md`: state the shared SQL portability rules (portable boolean aggregates; explicit type context for nullable parameters), the read-path regression target, and the static guard.
- `docs/deployment.md`: note the PostgreSQL read-path compatibility verification boundary without claiming a capacity envelope.
- `AGENTS.md`: add a concise persistence convention for the shared SQL rule and its guard.
- `plans/closure/public-production/021-status.md`: record fixes, regression tests, guards, verification commands/results, and disposition.
- `plans/registry.md` and `plans/subsystems/public-production-roadmap.md`: register and close M021; record M008 closed through M020 after the reproduction; keep M009 truthful until the matrix runs and then close it through its own evidence.
- `tests/tooling/test_closure_record_citations.py`: register the M020 and M021 closure records in `CLOSURE_RECORDS`.

## 13. Acceptance criteria

- Every identified shared-SQL defect is corrected in production SQL with identical SQLite behavior and passing PostgreSQL execution.
- The SQLite and PostgreSQL regression target fails on the baseline defects and passes after the fixes, including null and non-null filter cases and empty/aggregate counts.
- The static guard rejects both defect classes and passes the repository with no exception list.
- The PostgreSQL CI job runs the new regression target; unrelated CI gates remain unchanged.
- No schema, migration, configuration, route, protocol, runtime, ceiling, dependency, or public-disclosure change lands.
- Full Rust, no-default, tooling, ruff, pyright, release-doc, and diff checks pass.
- M021 closure and planning records are consistent with historical M006/M007 closure records.

## 14. Stop conditions

Stop and report rather than improvise when:

- A fix would require a schema, migration, new compatibility function, PostgreSQL extension, driver dependency, or configuration/protocol/runtime change.
- A test reveals a semantic difference between SQLite and PostgreSQL rather than a pure SQL-portability rejection, or requires changing public behavior.
- A PostgreSQL defect falls outside shared read-path SQL portability or requires reopening unrelated closed scope.
- Representative-hardware evidence cannot be obtained or sanitized safely.
- A historical closure/ADR/migration would have to be modified to make the records consistent.

## 15. Closure evidence required

The M021 closure record must contain the findings (both defect classes and every fixed call site), why earlier verification missed them, the exact SQL/test/guard/CI changes, commands actually run and their results on SQLite and PostgreSQL (local and representative-host evidence separately labeled), invariant/security/migration review, documentation/guard updates, unresolved findings (none or named severity), and registry/roadmap dispositions. It must not claim M009 envelope results from M021.

## 16. Handoff notes

- Rust tests are serial (`--test-threads=1`); strict Clippy (`-D warnings`) is required; no-default check/clippy must stay green.
- PostgreSQL tests require `EGGPOOL_TEST_POSTGRES_URL` and create disposable schemas; never print or commit the URL or credentials.
- The deadpool host is `sugarwookie@192.168.182.143`; run `ulimit -n 65535` before high-concurrency runs and source Cargo from `$HOME/.cargo/bin`.
- Preserve existing uncommitted M020 diagnostics/runner/evidence changes; do not overwrite user work or historical closure records.
- Clean temporary probe files and debug artifacts before final delivery; keep sanitized retained evidence only.
