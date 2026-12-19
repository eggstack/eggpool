# Public Production Milestone 5 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/005-port-public-telemetry-health-and-read-model-persistence.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-5--port-public-telemetry-health-and-read-model-persistence`

Repository baseline reviewed: `6f0b158c` (implementation head `e99a03b5`), schema head v87.

Implementation commits or pull requests:

- `90738a71` — start public-production M005: plan, registry, and roadmap active.
- `13c1d455` — port public read-model persistence and refine the SQL boundary scanner.
- `d22dabbb` — port catalog, health, model-info, and backup inspection persistence.
- `f9162d11` — port usage, dashboard, metrics, and retention persistence behind typed operations.
- `bdb3e9ea` — delete the persistence monolith and complete M005 read-model coverage.
- `e99a03b5` — align public stats window tests with bound UTC operations.

## 1. Executive finding

Milestone 005 is closed. Raw SQL and rusqlite types left every owned public,
telemetry, health, catalog, dashboard, read-model, runtime, backup, integration,
task-supervisor, and quota caller for typed operations under
`rust/src/db/domains/`. The 27 ported modules scan `(0, 0)` for SQL quotes and
driver imports, `rust/src/db/repositories.rs` is deleted, and
`ALLOWED_UNPORTED` is empty.

The M005 owners now declare 56 operations across 14 namespaces:
`public_site_content.rs` (14), `public_offering.rs` (5), `public_stats.rs` (3),
`public_read_models.rs` (1), `model_info_facts.rs` (1), `backup.rs` (1),
`catalog.rs` (5), `models.rs` (2), `ping.rs` (3), `dashboard.rs` (5),
`usage.rs` (6), `health.rs` (8), `metrics.rs` (1), and `retention.rs` (1).
Each operation declares an `OperationSpec`, exposes `ALL`, and states the
PostgreSQL primitive M006 must supply. Public page, pricing, statistics,
dashboard, catalog, health, retention, task, and backup behavior is unchanged;
every public byte, figure, disclosure boundary, route, CSP, and validator
stays as shipped.

Time-window operations no longer embed shared-path SQLite `datetime('now', ...)`
expressions: public statistics and usage windows bind explicit half-open UTC
epoch bounds to `datetime(?N, 'unixepoch')` placeholders, and retention and
metrics selection use the same UTC window helpers. SQLite-only maintenance is
behind `PersistenceCapability::SqliteMaintenance`; a non-SQLite capability
refuses it with `PersistenceError::UnsupportedCapability` instead of no-oping.

The reusable contract suite now has 11 tests: the previous suite plus the M005
operation catalog (56 operations across 14 namespaces), UTC window boundaries,
catalog refresh merge-preserve, health hydration fail-closed, retention
oldest-first bounds, empty read models, and PostgreSQL capability refusal. The
boundary guard's allowance is now `{}` with 27 `PORTED_M005_MODULES` sentinels
and a deliberate-reintroduction test.

No schema migration, configuration leaf, route, dependency, public response, or
runtime/ceiling behavior changed: schema head remains v87, the protected-path
diff is empty, and the single SQLite connection/gate/worker, WAL/NORMAL,
checkpoint/backup, and streaming bridge are untouched.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Public site content, offering, rates, statistics, public read model, and dashboard read paths use typed persistence operations while keeping every public byte, figure, disclosure boundary, route, CSP, script-free rule, and fresh pricing projection unchanged | `rust/src/db/domains/public_site_content.rs`, `public_offering.rs`, `public_stats.rs`, `public_read_models.rs`, `dashboard.rs`; `rust/src/public_site.rs`, `public_site_content.rs`, `public_site_docs.rs`, `public_offering.rs`, `public_stats.rs`, `server/public_site.rs`, `server/dashboard/routes.rs`, `server/dashboard/admin.rs`, `server/dashboard/api.rs`, `server/dashboard/offering.rs`, `server/dashboard/render/`; public site, model, comparison, pricing, statistics, disclosure, cache, and period tests in the full suite; `tests/tooling/test_public_page_validators.py`, `test_public_pricing.py`, `test_public_stats_disclosure.py` | pass | Pages keep the shipped acquisition counts; `listed_plans` and `public_rates` are read fresh per request. |
| Catalog, health, model-info, backup inspection, task-supervisor, integration, operator, runtime, and quota persistence use typed operations without moving policy into SQL | `rust/src/db/domains/catalog.rs`, `health.rs`, `model_info_facts.rs`, `backup.rs`, `models.rs`, `ping.rs`; `rust/src/catalog/reads.rs`, `cache.rs`, `refresh.rs`, `rust/src/health/repository.rs`, `rust/src/operations/backup.rs`, `integrations.rs`, `metrics.rs`, `model_info_facts.rs`, `operator.rs`, `rust/src/task_supervisor.rs`, `rust/src/quota/estimator.rs`, `rust/src/runtime.rs`, `rust/src/server/health.rs`; catalog, health, durable-health, task-supervisor, backup, quota, and runtime targets in the full suite; `catalog_refresh_batch_merges_new_rows_without_withdrawing_existing_rows` and `durable_health_state_hydrates_and_repository_failure_fails_closed` in `rust/tests/persistence_contract.rs` | pass | Merge-preserve catalog refresh, fail-closed health hydration, backoff/quarantine, backup inspection, and task failure behavior are unchanged; `BackupOperation::InspectStagedDatabase` returns `StagedDatabaseInspectionError` to the existing backup owner. |
| Shared time-window, retention, metrics, and public statistics queries use backend-neutral UTC window operations with boundary tests | `rust/src/public_stats.rs`; `rust/src/db/domains/usage.rs`, `dashboard.rs`, `metrics.rs`, `retention.rs`; time helpers in `rust/src/db/contract`; `fixed_clock_and_utc_window_boundaries_are_explicit`, `retention_tick_uses_oldest_first_order_and_enforces_batch_bounds`, and `empty_read_models_return_empty_or_zeroed_projections` in `rust/tests/persistence_contract.rs`; `tests/tooling/test_public_stats_windows.py`, `test_public_stats_periods.py`, `test_public_stats_latency_histogram.py`, `test_retention_configuration.py` | pass | Windows are explicit half-open UTC bounds bound as `?1` and `?2` (plus `?3` for the preceding window and retention cohort) into `datetime(?N, 'unixepoch')`; source split (rollups vs requests), percentile rules, cache/read budget, and retention bounds are preserved. |
| SQLite-only maintenance sits behind an explicit capability operation that a PostgreSQL capability refuses with a typed error | `PersistenceCapability::SqliteMaintenance`, `PersistenceCapabilities::require`, `PersistenceError::UnsupportedCapability`; `postgresql_refuses_sqlite_maintenance_with_a_typed_capability_error` in `rust/tests/persistence_contract.rs`; SQLite backup/checkpoint/qualification tests in the full suite | pass | SQLite maintenance behavior is unchanged; no PostgreSQL adapter or PostgreSQL runtime capability is implemented in this milestone. |
| No raw SQL or rusqlite type remains in an owned module outside `rust/src/db/`, the persistence monolith is deleted, and the guard fails on deliberate reintroduction | `tests/tooling/test_persistence_boundary.py` (`ALLOWED_UNPORTED = {}`, 27 `PORTED_M005_MODULES` entries, deliberate-reintroduction test); scanner census `{}`; `rust/src/db/repositories.rs` absent; `rust/src/db/domains/models.rs` and `ping.rs` added; shared types in `rust/src/db/types.rs` | pass | The only direct SQL/driver modules are `rust/src/db/` adapters; no new allowlist entry exists. |
| The contract suite covers M005 read-model, time-window, catalog, health, retention, capability, and failure scenarios and fails on a deliberately broken fixture | `rust/tests/persistence_contract.rs`: 11 tests passed, including the owned operation catalog asserting 56 M005 operations across 14 namespaces, `sqlite_contract_suite_runs_every_case`, `sqlite_contract_exposes_expected_capabilities_and_specs`, and the deliberately broken fixture cases | pass | The suite runs on SQLite sequentially; PostgreSQL concurrency remains M006 and M009 work. |
| No schema, migration, configuration, route, dependency, or runtime/ceiling change | protected-path diff over `rust/assets`, `rust/Cargo.toml`, `rust/Cargo.lock`, `rust/src/config.rs`, and `rust/src/server/mod.rs` is empty; 87 migration files and checksums unchanged; schema head v87; full suite and tooling guards pass | pass | No new connection, cache, task, or background actor; the single SQLite gate/worker and WAL/NORMAL are unchanged. |
| Default and no-default builds, formatting, strict lint, serial suite, tooling, and release-doc validation pass | `cargo fmt --check`, strict Clippy (default and no-default), no-default `cargo check`, full serial `cargo test`, `persistence_contract`, `uv run pytest tests/tooling/`, Ruff format/check, Pyright, `scripts/validate_release_docs.py`, and `git diff --check` all exit 0 | pass | Local verification on macOS arm64; no CI run is claimed. |
| Documentation describes the final M005 persistence ownership, the empty boundary allowance, and the M006 handoff | `architecture/deep-dive-database.md` M005 section; `architecture/overview.md`, `deep-dive-background.md`, `deep-dive-catalog.md`, `deep-dive-dashboard.md`, `deep-dive-health.md`, `deep-dive-metrics.md`, `deep-dive-models.md`, `deep-dive-request-lifecycle.md`, `deep-dive-runtime.md`, `persistence-control-projection-investigation.md`; `.opencode/skills/architecture/SKILL.md`; `validate_release_docs.py` pass | pass | Ownership wording only; the PostgreSQL concurrency checklist and M006 handoff remain as recorded. |

## 3. Production implementation evidence

- `rust/src/db/domains/public_site_content.rs`: `PublicSiteContentOperation` (14 operations: `ReadState`, `ReadPages`, `ReadPage`, `ReadMarkdownPage`, `ReadMarkdownPageSummaries`, `ReadShell`, `WriteState`, `WritePage`, `WriteMarkdownPage`, `DeleteMarkdownPage`, `SetPlanListed`, `ListedPlans`, `PublicRates`, `PlanListingFlags`), `public_site_content_operation_spec`; public site state, pages, markdown summaries, shell, plan-listing flag, plan listing, and public-rate persistence.
- `rust/src/db/domains/public_offering.rs`: `PublicOfferingOperation` (5 operations: `ReadDeclared`, `AddModel`, `RemoveModel`, `SetOrder`, `AddAllServed`), `public_offering_operation_spec`; the operator declaration and published offering projection reads.
- `rust/src/db/domains/public_stats.rs`: `PublicStatsOperation` (3 operations: `ReadAggregate`, `ReadPeriod`, `ReadBenchmarkInputs`), `public_stats_operation_spec`; aggregate- and request-backed period windows and benchmark inputs.
- `rust/src/db/domains/public_read_models.rs`: `PublicReadModelOperation` (1 operation: `PublishedPageInputs`), `public_read_model_operation_spec`; the single-acquisition public page composites.
- `rust/src/db/domains/model_info_facts.rs`: `ModelInfoFactsOperation` (1 operation: `Mutate`), `model_info_facts_operation_spec`; operator model-fact storage.
- `rust/src/db/domains/backup.rs`: `BackupOperation` (1 operation: `InspectStagedDatabase`), `backup_operation_spec`; staged-database inspection with `StagedDatabaseInspectionError`.
- `rust/src/db/domains/catalog.rs`: `CatalogOperation` (5 operations: `ListModels`, `ListProviderModels`, `ListAccountModelSupport`, `ListRefreshState`, `ApplyPersistenceBatch`), `catalog_operation_spec`; catalog reads, cache/refresh state, and the refresh persistence batch.
- `rust/src/db/domains/models.rs`: `ModelOperation` (2 operations: `List`, `Get`), `model_operation_spec`; moved out of the deleted monolith.
- `rust/src/db/domains/ping.rs`: `PingOperation` (3 operations: `Recent`, `LatestGrouped`, `Record`), `ping_operation_spec`; moved out of the deleted monolith.
- `rust/src/db/domains/dashboard.rs`: `DashboardOperation` (5 operations: `TranscodingSummary`, `Timeseries`, `GroupedTimeseries`, `ObservabilityStats`, `Load`), `dashboard_operation_spec`.
- `rust/src/db/domains/usage.rs`: `UsageOperation` (6 operations: `ReadUsageWindows`, `ReadPublicStats`, `ReadPublicPeriod`, `ReadSummary`, `ReadDashboardSummary`, `ReadBasicDashboardSummary`), `usage_operation_spec`; UTC window helpers (`database_utc_now`, `utc_window_ending_at`, `utc_window_bounds`) and the public-stats window constants.
- `rust/src/db/domains/health.rs`: `HealthOperation` (8 operations: `ReadBackoffs`, `UpsertBackoff`, `ClearBackoffs`, `ExpireBackoffs`, `ReadQuarantines`, `UpsertQuarantine`, `ClearQuarantine`, `ExpireQuarantines`), `health_operation_spec`.
- `rust/src/db/domains/metrics.rs`: `MetricsOperation` (1 operation: `RecordRollups`), `metrics_operation_spec`.
- `rust/src/db/domains/retention.rs`: `RetentionOperation` (1 operation: `Cleanup`), `retention_operation_spec`; bounded oldest-first retention selection.
- `rust/src/db/domains/mod.rs` registers the M005 owners; `rust/src/db/repositories.rs` is deleted and `rust/src/db/types.rs` carries the shared persistence types.
- Shared persistence contract: `PersistenceCapability::SqliteMaintenance`, `PersistenceCapabilities::require`, `PersistenceError::UnsupportedCapability`, and the `PersistenceCapabilities::postgresql()` capability shape whose SQLite-maintenance request is refused; no PostgreSQL adapter is added.
- Callers updated to the typed operations: `rust/src/public_site.rs`, `public_site_content.rs`, `public_site_docs.rs`, `public_offering.rs`, `public_stats.rs`, `catalog/reads.rs`, `cache.rs`, `refresh.rs`, `health/repository.rs`, `operations/backup.rs`, `integrations.rs`, `metrics.rs`, `model_info_facts.rs`, `operator.rs`, `runtime.rs`, `task_supervisor.rs`, `quota/estimator.rs`, `server/health.rs`, `server/public_site.rs`, and the dashboard routes, admin, API, offering, render, and test modules.
- `rust/tests/persistence_contract.rs`: 11 tests; the `OwnedOperationContracts` catalog asserts the 56 M005 operations across 14 namespaces; added UTC window, catalog refresh merge, health hydration fail-closed, retention order/bounds, empty read models, PostgreSQL capability refusal, and broken-fixture cases.
- `tests/tooling/test_persistence_boundary.py`: `ALLOWED_UNPORTED = {}`; 27 `PORTED_M005_MODULES` sentinels with a deliberate-reintroduction test; the `SELECT_QUOTE`/`SELECT_SQL_SIGNAL` scanner now recognizes single-quote and SQL-signal strings, with positively and negatively tested heuristics.
- Tooling guards retargeted to the typed owners and preserved or strengthened: `test_public_page_validators.py` (single acquisition), `test_public_pricing.py` (uncached pricing projections), `test_public_stats_windows.py`, `test_public_stats_periods.py`, `test_public_stats_latency_histogram.py`, `test_public_stats_disclosure.py`, `test_retention_configuration.py`, and `test_closure_record_citations.py` (exact historical relocated-citation exemptions, no new exemption).
- Documentation: `architecture/deep-dive-database.md` records M005 ownership, SQL only under `rust/src/db/`, the empty boundary allowance, the 27 sentinels, and the M005 contract coverage; `architecture/overview.md`, `deep-dive-background.md`, `deep-dive-catalog.md`, `deep-dive-dashboard.md`, `deep-dive-health.md`, `deep-dive-metrics.md`, `deep-dive-models.md`, `deep-dive-request-lifecycle.md`, `deep-dive-runtime.md`, `persistence-control-projection-investigation.md`, and `.opencode/skills/architecture/SKILL.md` carry the persistence-ownership wording.

## 4. Verification executed

### Commands run

All commands were run locally on macOS arm64 at implementation head `e99a03b5` (local verification; no CI run is claimed).

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
git diff --check
```

Boundary evidence commands: the persistence scanner over the workspace and the 27 ported modules; the `ALLOWED_UNPORTED` and `PORTED_M005_MODULES` census in `tests/tooling/test_persistence_boundary.py`; the protected-path `git diff --name-only 90738a71..HEAD` over `rust/assets`, `rust/Cargo.toml`, `rust/Cargo.lock`, `rust/src/config.rs`, and `rust/src/server/mod.rs`; the migration count and schema head check; the operation enumeration and namespace count in `rust/tests/persistence_contract.rs`.

### Results

- Formatting check exited 0; strict Clippy (default and no-default) and the no-default `cargo check` exited 0.
- Full workspace serial suite: 130 test binaries reported `test result: ok`, 2,131 passed, 0 failed, 3 ignored, exit 0.
- Focused `persistence_contract` target: 11 passed, 0 failed, 0 ignored, exit 0, including the M005 operation catalog, UTC window, catalog refresh, health hydration, retention bounds, empty read-model, capability-refusal, and broken-fixture cases.
- Tooling: `tests/tooling/` 603 passed, 1 skipped; focused public/pricing/statistics/validator guards 66 passed; Ruff format reports 119 files already formatted; Ruff check reports all checks passed; Pyright exits 0 with no errors, warnings, or informations; `scripts/validate_release_docs.py` reports pass over 7 documents; `git diff --check` is clean.
- Boundary scanner: `_scan_workspace()` returns `{}`; `ALLOWED_UNPORTED` has 0 entries; `PORTED_M005_MODULES` has exactly 27 entries, all scanning `(0, 0)`.
- Operation census: 56 M005 operations across 14 namespaces (`public_site_content` 14, `public_offering` 5, `public_stats` 3, `public_read_model` 1, `model_info_facts` 1, `backup` 1, `catalog` 5, `models` 2, `ping` 3, `dashboard` 5, `usage` 6, `health` 8, `metrics` 1, `retention` 1), matching the contract suite's assertion.
- Protected paths: the diff over `rust/assets`, `rust/Cargo.toml`, `rust/Cargo.lock`, `rust/src/config.rs`, and `rust/src/server/mod.rs` since `90738a71` is empty; 87 migration files and `checksums.json` are unchanged; schema head is v87.

No PostgreSQL adapter or concurrent-session execution was exercised in this milestone; the contract suite runs on SQLite sequentially, and the operations' PostgreSQL requirements are declared for M006 and M009. No live operator session or PostgreSQL service was driven end to end.

## 5. Invariant review

- Every public page body, figure, metric definition, disclosure boundary, route, CSP, script-free rule, ETag/validator behavior, period vocabulary, and no-cache rule for pricing projections stays unchanged: the existing public-site, model, comparison, pricing, statistics, disclosure, cache, and period tests pass unchanged in the full suite and tooling guards.
- `listed_plans` and `public_rates` remain read fresh per request; no caching is introduced; public page composites keep their shipped single-acquisition shape and `test_public_pricing.py` plus `test_public_page_validators.py` guard them.
- Public statistics single-flight cache, read budget, period rules, source split (rollup-backed week and request-backed day), histogram/percentile lower bound, and cache identity stay as shipped; the window/period/histogram/disclosure guards pass.
- Health/quarantine hydration fail-closed behavior, durable backoff scope validation, catalog refresh merge/preserve semantics, retention bounds/order, task supervisor failure/backoff semantics, metrics flush, security-event separation, and backup/checkpoint behavior remain unchanged: the full suite and the contract cases (`catalog_refresh_batch_merges_new_rows_without_withdrawing_existing_rows`, `durable_health_state_hydrates_and_repository_failure_fails_closed`, `retention_tick_uses_oldest_first_order_and_enforces_batch_bounds`) pass.
- SQLite schema v87, 87 immutable migrations and checksums, the single connection/gate/worker, WAL/NORMAL, qualification hooks, and SQLite-only maintenance behavior are unchanged; SQLite maintenance now routes through `PersistenceCapability::SqliteMaintenance`, and a non-SQLite capability refuses it with `PersistenceError::UnsupportedCapability`; the protected-path diff is empty.
- No SQL or rusqlite type remains in an owned module outside `rust/src/db/`: the scanner returns `{}`; `ALLOWED_UNPORTED` is empty; the 27 `PORTED_M005_MODULES` sentinels fail any reintroduction.
- No nested lock or transaction is held across rendering, network I/O, or streaming: public page composites take one typed acquisition, rendering stays outside persistence, and no streaming bridge or response path changed; the existing cancellation and lifecycle tests pass.
- No new route, listener, or operator mutation exists; the public surface and operator control surface remain as shipped, and no read model or diagnostic exposes a new field.
- No secret, prompt, raw body, cache key, or additional per-user data enters logs, read models, or diagnostics: the new operations store and return only the values their existing owners already read, and no schema field was added.

## 6. Failure and recovery review

- Read failures retain each owner's existing fallback or error behavior: public site fallbacks, empty public stats, and health hydration fail-closed behavior are proven by the full suite and `durable_health_state_hydrates_and_repository_failure_fails_closed`; `empty_read_models_return_empty_or_zeroed_projections` proves an empty read model never invents a row; one failed read does not change another owner's rule.
- Cancellation: canceled reads drop results cleanly; no cross-request cache or single-flight beyond the shipped public statistics cache is added or altered; retention and metrics writes remain bounded by their existing cleanup target/order and maintenance budget.
- Writes (metrics/rollups/retention/task state/health) remain transaction-owned and idempotent where currently required; failed writes roll back and keep the existing error handling; the full suite passes.
- No connection or transaction is held across HTML rendering, upstream/provider I/O, or streaming; public page composites take one typed acquisition and render from owned values; catalog row decoding stays page-bounded/on-demand as shipped.
- Restart loses no new state; no schema or task-leadership change; SQLite checkpoint/backup behavior stays in the SQLite adapter; shared task leadership remains M007 work. The capability refusal ensures a PostgreSQL capability can never silently create a local SQLite file or no-op SQLite maintenance.
- Malformed/unauthorized input: the ports moved persistence only; validation, authorization, disclosure decisions, and error mapping remain in their existing owners; no new input surface or route exists.

## 7. Migration and compatibility review

No schema, migration, configuration, protocol, route, dependency, or public response change. Schema head remains v87 with 87 migration files and `checksums.json` unchanged; the schema manifest, migration inventory, and boundary tooling guards pass. The protected-path diff over `rust/assets`, `rust/Cargo.toml`, `rust/Cargo.lock`, `rust/src/config.rs`, and `rust/src/server/mod.rs` is empty.

Existing site content, offering, stats, catalog, health, task, metrics, and backup data remain valid; no data conversion is required. Public HTTP responses, headers, validators, CSP, disclosure boundaries, and caching behavior remain identical, and dashboard/console internal API reads keep their shape. Internal Rust APIs moved to typed `db::domains` operations; `rust/src/db/repositories.rs` was deleted, with shared types moved to `rust/src/db/types.rs` and callers updated without error-mapping or behavior change. Rollback is the reverse code change; no second persistence implementation was created, and the 27 ported modules remain owned callers of the typed operations.

Time-window compatibility: shared callers bind explicit UTC epoch windows to `datetime(?N, 'unixepoch')` instead of relying on a SQLite date-string assumption; SQLite retains its exact prior window results, and the same operations accept dialect-supplied bounds for M006. Adapter-owned SQLite `datetime('now')` expressions remain only inside `rust/src/db/` owners (`dashboard.rs` period `CASE` queries, `registration.rs`, and `billing_delivery.rs`) and are recorded below for M006 dialect equivalents.

## 8. Security review

- No new endpoint, listener, outbound call, authority, role, CSRF rule, or operator surface was added; the public site, registration, invitation, and member surfaces keep their existing gates and CSRF rules.
- Secrets and credentials stay out of persistence additions, diagnostics, logs, and the contract suite: the new operations return stored values only to existing domain logic; public site state, offering, and contact data carry no provider secret; the contract suite is secret-free and uses no live credentials.
- No raw prompt, request body, cache key, or API key is stored or logged by the new operations; the schema and row types carry no new secret field.
- Disclosure boundaries are preserved: public statistics disclosure, period, histogram, and public site/offering guards pass unchanged; `public_model_facts::UNKNOWN` and `NOT_PRICED` keep their shipped distinction; `listed_plans` and `public_rates` remain uncached.
- Privilege bounds, redaction, and DoS bounds are unchanged: no input surface was added; the public statistics read budget and single-flight cache, retention batch bounds/target, and catalog per-response decoding bound stay as shipped; `operations/backup.rs` keeps inspection behind its capability and existing operator authority.
- Audit behavior is preserved: no audit-manipulating or new security-event path changed; security events remain separate and secret-free; the full suite's audit and disclosure tests pass.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` adds the M005 persistence-ownership section: SQL only under `rust/src/db/`, `ALLOWED_UNPORTED = {}`, the 27 `PORTED_M005_MODULES` sentinels, the 56 operations across 14 namespaces, the UTC window operations, the SQLite-only capability boundary, and the M005 contract coverage; the M004 PostgreSQL concurrency checklist remains the M006 handoff.
- `architecture/overview.md`, `deep-dive-background.md`, `deep-dive-catalog.md`, `deep-dive-dashboard.md`, `deep-dive-health.md`, `deep-dive-metrics.md`, `deep-dive-models.md`, `deep-dive-request-lifecycle.md`, `deep-dive-runtime.md`, `persistence-control-projection-investigation.md`, and `.opencode/skills/architecture/SKILL.md` update persistence-ownership wording only.
- Guard documentation remains accurate: `tests/tooling/test_persistence_boundary.py` states the empty allowance and the 27 M005 sentinels; the public page/pricing/statistics/retention guards' docstrings describe the typed owners.
- No operator command, configuration key, diagnostic procedure, or recovery instruction changed; no runtime behavior changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The contract suite runs on SQLite sequentially; the PostgreSQL adapter and concurrent sessions are not exercised here. | SQLite's serialized gate proves the operation catalog, UTC window results, and capability refusal, not the PostgreSQL schema/concurrency contract. | Implement the PostgreSQL adapter and paired schema/migration authority in public-production M006, then rerun the contract and concurrency-shaped cases with separate PostgreSQL sessions and qualify under load in public-production M009. |
| low | Adapter-owned SQLite `datetime('now')` expressions remain in `rust/src/db/domains/dashboard.rs` (period `CASE` queries), `rust/src/db/domains/registration.rs`, and `rust/src/db/domains/billing_delivery.rs`. | These are inside `rust/src/db/` owners rather than shared callers, but the PostgreSQL backend needs dialect equivalents for exact window parity. | Supply PostgreSQL equivalents and parity tests in public-production M006; keep them in the backend adapter or dialect-owned expressions, never in shared callers. |
| low | SQLite-only maintenance refusal is exercised only through the `PersistenceCapabilities::postgresql()` capability shape; the compiled PostgreSQL backend, configuration refusal, and CLI backup/restore/checkpoint refusals are not implemented. | No PostgreSQL runtime path exists yet to prove end-to-end refusal behavior. | Implement the PostgreSQL backend, compiled feature/no-default refusal path, and command capability checks in public-production M006. |
| low | Public, dashboard, backup, and retention query behavior has SQLite query-plan coverage only; no PostgreSQL plan or index parity measurement exists. | Index-backed predicates and orderings used by hot public/retention/dashboard reads are not yet proven on PostgreSQL. | Validate schema/index parity and hot query plans in public-production M006, then measure under load in public-production M009. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 005 is closed and the next dependency may proceed. All exit conditions are met: every listed public, telemetry, health, catalog, dashboard, model-info, task, runtime, backup, integration, operator, and quota module and the remaining repository slices use typed persistence operations; no raw SQL or rusqlite import remains outside `rust/src/db/` backend adapters; every public page, output, figure, disclosure boundary, route, and header stays unchanged; pricing projections remain uncached; statistics windows, cache, budget, and period rules are unchanged; retention, catalog, health, task, and backup behavior is unchanged; time-window and retention operations are backend-neutral and boundary-tested; SQLite maintenance is an explicit typed capability; no schema, migration, configuration, dependency, or runtime behavior changed; the boundary allowance is empty and fails on deliberate violation; and default/no-default checks, the full serial suite, tooling, and documentation validation pass.

The hard dependency that blocked `public-production` M006 — `public-production` M005 closure — is satisfied, and ADR-0042 is accepted, so `public-production` M006 is promoted to ready in the same commit as this record. Its qualification still requires an operational PostgreSQL service, which is not claimed to exist here. `public-production` M007 remains blocked on M006 closure and ADR-0043 acceptance; `public-production` M009 remains blocked on M007 and M008; `public-production` M010–M012 remain ready as recorded.

## 12. Registry updates

Applied in the same commit as this record: `plans/registry.md` moves the public-production M005 row in the dependency-ready table to `implemented` with this closure record; removes the public-production M006 row from the blocked-work table and adds the M006 row to the dependency-ready table; adds M005 to the recently-closed table; and updates the public-production subsystem summary to record M005 closed, M006 ready, and M007/M009 blocked.
`plans/implementation/public-production/005-port-public-telemetry-health-and-read-model-persistence.md` moves its status from `active` to `implemented`; the public-production M006 implementation plan moves its status from `blocked` to `ready` with the M005 closure and ADR-0042 acceptance recorded; `plans/subsystems/public-production-roadmap.md` moves the M005 row to `closed` with this record's path and promotes the M006 row to `ready`.
