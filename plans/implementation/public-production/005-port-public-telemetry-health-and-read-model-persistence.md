# Public Production Milestone 5 — Port public, telemetry, health, and read-model persistence

Status: implemented

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-5--port-public-telemetry-health-and-read-model-persistence`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — disclosure boundaries (invariants 13-14) and invariant 4; SQLite topology preserved.
- `plans/000-long-term-specification.md#5-performance-posture` — no runtime or ceiling change.
- `plans/000-long-term-specification.md#6-non-goals` — no scripted public surface, no second domain implementation.

Applicable ADRs:

- Proposed: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md`.
- Accepted: public-site/statistics ADRs 0017, 0019, 0024, 0028-0036 as applicable to the unchanged output (no presentation or disclosure change).

Primary class: infrastructure

## 1. Objective

Complete the domain port to the shared persistence contract by moving public-content/offering, public statistics and dashboard read models, model-info/operator fact stores, metrics/retention/integration/backup maintenance, task-supervisor persistence, catalog reads/cache/refresh, health repository state, runtime, and remaining `db/repositories.rs` slices behind typed repository operations. Preserve every public byte, figure, disclosure boundary, retention outcome, and SQLite behavior. After this milestone no domain or server module outside `rust/src/db/` embeds SQL or driver types.

## 2. Why this milestone is blocked

Hard dependency: `public-production` M004 must close so the money/admission/coordinator slice is ported and the shared repository module is split. This plan is ready after that: owned modules and read-model tests are known, and no schema or public-output change is allowed.

## 3. Current implementation evidence

- **Public content/read models:** `rust/src/public_site_content.rs` (~32 SQL call sites) owns public site state/pages/summary/rates reads; `rust/src/public_offering.rs` (~11) owns the published offering; `rust/src/public_stats.rs` (~10) owns statistics projections; `rust/src/operations/model_info_facts.rs` (~14) owns operator model facts.
- **Dashboard/runtime/operator reads:** `rust/src/server/dashboard/routes.rs`, `admin.rs`, `render/runtime.rs`, and `tests.rs` contain read-model and test SQL; `rust/src/runtime.rs` and `rust/src/operations/{metrics,integrations,backup}.rs` contain maintenance/read SQL (~3-12 each).
- **Catalog/health/tasks:** `rust/src/catalog/reads.rs`, `cache.rs`, and `refresh.rs` own catalog persistence/refresh; `rust/src/health/repository.rs` (~17) hydrates and saves backoff/quarantine state; `rust/src/task_supervisor.rs` accesses persistence for task state/lifecycle. `rust/src/db/repositories.rs` (~146 call sites) still holds remaining catalog/health/request/analytics read helpers.
- **Time/SQL dialect usage:** SQLite-specific time expressions (including `datetime('now')` occurrences in source paths) and analytics/retention predicates are embedded in these modules; the contract must replace shared-path SQLite time expressions with UTC/logical-window operations or dialect-owned equivalents.
- Existing tests include `public_site`, `public_site_content`, `public_site_models`, `public_site_model_pages`, `public_stats` and period/disclosure guards, dashboard tests, `catalog`, `health`, `durable_health_effects`, `quota`-related read tests, retention/metrics/backup tests, and task-supervisor tests.

## 4. Invariants that must not regress

- Every public page body, figure, metric definition, disclosure boundary, route, CSP, script-free rule, ETag/validator behavior, period vocabulary, and no-cache rule for pricing projections stays unchanged. Public HTML stays server-rendered and free of scripts/third-party assets/new palette roles.
- `listed_plans` and `public_rates` remain read fresh per request; no caching is introduced anywhere. Public statistics single-flight cache, read budget, period rules, and cache identity stay as shipped.
- Health/quarantine hydration fail-closed behavior, durable backoff scope validation, catalog refresh merge/preserve semantics, retention bounds/order, task supervisor failure/backoff semantics, metrics flush, security event separation, and backup/checkpoint behaviors remain unchanged.
- SQLite schema v87/migrations/checksums, single connection/gate/worker, WAL/NORMAL, qualification hooks, and SQLite-only maintenance remain unchanged.
- No SQL or rusqlite type remains in owned modules; no nested lock or transaction is held across rendering, network I/O, or streaming.
- No secret, prompt, raw body, cache key, or additional per-user data enters logs, read models, or diagnostics. No new route or operator mutation.

## 5. Scope

### In scope

- Typed read/write operations for public site content (state/pages/markdown summaries), public offering, public statistics windows/projections, public rates/read models, model-info facts, metrics/usage rollups, retention cleanup, integration/backup state reads, catalog persistence/cache/refresh, health repository hydrate/save, task-supervisor persisted state, runtime/dashboard read models, and the remaining `db/repositories.rs` helpers.
- Backend-neutral time-window operations for statistics, retention, metrics, health, and request/completion queries: shared operation semantics use UTC and explicit window boundaries; dialect adapters supply SQLite/PostgreSQL expressions as needed. No behavioral difference in windows/periods.
- SQLite maintenance/backup/checkpoint calls behind capability operations so the future PostgreSQL adapter can refuse/disable them cleanly.
- Deletion/final split of `db/repositories.rs` once all slices move; the only remaining direct SQL lives in backend adapter modules.
- Contract-suite coverage for read-model/analytics/retention/health/catalog operations and time-window boundaries; guard allowlist update.

### Explicitly out of scope

- PostgreSQL adapter implementation, migration baseline, config, or pool (`public-production` M006).
- Multi-instance shared health/quota refresh, task leader leases, or shared throttles (`public-production` M007).
- Changing public presentation/design/figures/routes or adding operator features.
- Changing retention policy/defaults, caching policy, metrics semantics, backup archive format, catalog refresh semantics, or health policy.
- Schema migration, index changes, or runtime/ceiling changes.

## 6. Required production changes

- **Public/read-model repositories:** typed operations for site content state/pages/markdown summaries, published offering reads/writes, plan/rate projections (fresh per request), public statistics period data (rollup-backed and request-backed sources with exact window/aggregation semantics), public latency/geo data if read through SQL, model facts, and dashboard read models. Public renderers receive the same typed values and render byte-identically.
- **Catalog/health/telemetry:** typed operations for catalog reads/cache/refresh merge-preserve behavior, model metadata/account-support data, health backoff/quarantine reads/writes/hydration, metrics/usage rollup writes/reads and retention selection, task-supervisor state, and operator model-info fact storage. Do not move health/quota policy into SQL; only persistence moves.
- **Task supervisor/backup/runtime:** expose typed persistence operations used by task supervision, backup inspection/state, and runtime control-plane reads; keep SQLite backup/checkpoint implementation in the SQLite adapter and make the shared interface expose capability/typed refusal for backends that do not support SQLite maintenance. Do not add task leader election yet.
- **Time and aggregation semantics:** replace shared-path SQLite-specific time expressions with operations/parameters using explicit UTC boundaries or dialect-defined equivalents. Preserve exact period definitions (1h/6h/12h/24h/2d/7d/14d/30d where public stats owns them), rollup vs request-backed source choice, histogram/quantile rules, week/day split, retention cutoffs, and ordering. Add contract tests around boundary timestamps and empty windows.
- **SQLite query preservation:** keep index-backed predicates/orderings used by hot public/retention/dashboard reads; verify query plans where an operation's SQL is reshaped. Do not add an index or migration in this milestone; any needed schema change is a stop/plan item.
- Move owned SQL from all listed modules and the remaining `db/repositories.rs` into domain-named persistence modules; remove raw SQL/rusqlite imports from owned modules and delete the shared monolith when empty.
- Ensure no cross-request cache is introduced for public content/pricing beyond shipped caches; method signatures must not tempt handlers to cache read values.

## 7. Ordered work packages

### Work package A — Public site content, offering, rates, and statistics read models

Intent: port all public read paths while keeping every byte and disclosure boundary identical.

Required changes:

- Move public site content, offering, rates, public statistics, and public page read queries into typed operations; ensure each page still takes the shipped acquisition count and reads pricing projections fresh.
- Preserve period/window, source selection (rollups vs requests), aggregation, percentile lower-bound, model-author/share, geography, benchmark/fact, and cache/budget rules; no cache or predicate change.
- Update public-site tests to use typed fixtures while asserting unchanged bodies/headers.

Acceptance evidence: public site/directory/model/comparison/pricing/statistics tests and disclosure/cache guards pass byte-identically; page acquisition counts stay within shipped bounds; owned modules contain no raw SQL.

### Work package B — Catalog, health, model-info, and task/backup runtime persistence

Intent: port remaining operational stores without moving policy into SQL.

Required changes:

- Move catalog reads/cache/refresh persistence, account/model metadata reads, health repository hydrate/save, model-info facts, task-supervisor SQL, runtime reads, and integration/backup state SQL into typed operations.
- Keep merge-vs-replace catalog refresh semantics, health validation/hydration fail-closed behavior, quarantine/backoff records, and task failure/backoff behavior unchanged.
- Put SQLite backup/checkpoint/maintenance operations behind capability operations with explicit SQLite-only scope; keep archive format/behavior identical.

Acceptance evidence: catalog/health/lifecycle/task/operations tests pass; health hydration and catalog refresh tests prove unchanged outcomes; capability tests show SQLite maintenance still works and a non-SQLite capability is typed/refused (without implementing PostgreSQL yet).

### Work package C — Dashboard/read models, retention, metrics, and time semantics

Intent: finish read models and make time windows backend-neutral.

Required changes:

- Port dashboard routes/admin/runtime reads and tests, retention selection/cleanup, metrics writes/reads, and remaining query helpers to typed operations.
- Replace SQLite date/time expressions in shared operation code with explicit UTC/window parameters or backend capability expressions; ensure clock/source rules keep statistics windows and retention bounds exact.
- Preserve dashboard output/field names, empty states, and access fences; no presentation changes.
- Add contract tests for boundary timestamps, period windows, retention cutoff/order, and empty datasets.

Acceptance evidence: dashboard/retention/metrics/public-stats tests pass; time-boundary contract cases pass; no SQLite date-string assumption leaks into shared operations.

### Work package D — Delete monolith, tighten guard, and port-completion census

Intent: leave no raw SQL outside `rust/src/db/`.

Required changes:

- Move the final remaining `db/repositories.rs` helpers into domain persistence modules and remove the monolith once empty.
- Remove all owned modules from the raw-SQL/driver guard allowlist; add a deliberate re-introduction failure test. The only allowed direct SQL/driver modules are `rust/src/db/` backend adapters (and test fixtures designed for adapter testing).
- Produce a census proving every former SQL-bearing module now calls typed operations and that schema/manifest unchanged; document the final repository ownership map for Milestone 6.

Acceptance evidence: guard allowlist is empty of domain/server modules and fails on deliberate violation; module census matches; full suite passes; architecture docs updated.

## 8. Failure, cancellation, restart, contention semantics

- Read failures retain the existing per-page/owner fallbacks or errors (for example public site fallbacks, empty public stats behavior, health hydration fail-closed); one failed read does not change another owner's rule.
- Canceled reads drop results cleanly; no cross-request cache or single-flight beyond shipped public stats cache is added or altered.
- Writes (metrics/rollups/retention/task state/health) remain transaction-owned and idempotent where currently required; failed writes roll back and keep existing error handling. Retention stays bounded by its existing cleanup budget/target and order.
- No connection or transaction is held across HTML rendering, upstream/provider I/O, or streaming; large catalog row decoding/parsing stays bounded and on-demand as shipped.
- Restart loses no new state; no schema or task-leadership change. SQLite checkpoint/backup behavior remains in the SQLite adapter. Shared task leadership is Milestone 7.

## 9. Compatibility and migration

- No schema/migration/config/route/public-output change; v87 database and checksums unchanged. Existing site content, offering, stats, catalog, health, task, metrics, and backup data remain valid.
- Public HTTP responses, headers, validators, CSP, disclosure, and caching remain identical. Dashboard/console internal API reads keep their shape.
- Internal Rust APIs move to typed operations; domain error mapping unchanged.
- Rollback returns to prior SQL without data conversion.

## 10. Required tests

- Focused public targets: `public_site`, `public_site_content`, `public_site_models`, `public_site_model_pages`, `public_stats` and related disclosure/cache/period guards; dashboard tests.
- Focused operational targets: `catalog`, `health`, `durable_health_effects`, `quota` read tests, `database_compatibility`, retention/metrics/task-supervisor/backup tests as present (choose exact target names during implementation and record them).
- Contract tests for read models, time-window boundaries, catalog refresh, health hydrate/save, retention selection, and capability refusal.
- Tooling suite via `uv run pytest tests/tooling/ -q --tb=short` including public-site/pricing/stats guards and raw-SQL guard.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
git diff --check
~~~

Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `architecture/deep-dive-database.md` — final repository ownership map and completion of the raw-SQL boundary for domain/server modules.
- `architecture/deep-dive-dashboard.md`, `deep-dive-catalog.md`, `deep-dive-health.md`, `deep-dive-metrics.md`, `deep-dive-background.md`, `deep-dive-public-site.md` if present — update persistence ownership only where the architecture description changes; no behavior/policy change.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, closure/status on completion.

## 13. Acceptance criteria

- All listed public/telemetry/health/catalog/dashboard/task/runtime modules and the remaining `db/repositories.rs` slices use typed persistence operations; no raw SQL or rusqlite imports remain outside `rust/src/db/` backend adapters (or test fixtures explicitly limited to adapter tests).
- Every public page/output/figure/disclosure/route/header stays unchanged; pricing projections remain uncached; stats windows/cache/budget unchanged; retention/catalog/health/task/backup behavior unchanged.
- Time-window/retention/aggregation operations are backend-neutral and boundary-tested; no SQLite date-string assumption leaks into shared operations.
- SQLite maintenance/backup capability is explicitly typed and SQLite-owned; no PostgreSQL behavior is added yet.
- No schema/migration/config/dependency change; guards shrink to no domain allowances and fail on deliberate violation; full verification passes.

## 14. Stop conditions

Stop and report rather than improvise when:

- `public-production` M004 is open or a shared operation cannot be expressed without raw SQL in the domain module;
- a public byte/figure/disclosure/route/CSP/caching behavior would change;
- a time-window or retention semantic cannot be preserved by the contract without schema change;
- health hydration/backoff/quarantine fail-closed behavior, catalog refresh merge semantics, or retention bounds would change;
- SQLite maintenance/backup behavior or qualification hooks would change;
- a hot query would lose its index/plan and require a migration or new index;
- test coverage would need to weaken closed public-site/statistics guards or edit historical closure records.

## 15. Closure evidence required

- Module/repository ownership census and diff summary; raw-SQL/driver guard allowlist empty of domain/server modules with deliberate-violation failure proof.
- Public site/pricing/statistics/dashboard/catalog/health/retention/task tests and contract/time-boundary test results.
- Proof pricing projections are not cached, disclosure boundaries and header/body behavior unchanged, and schema/migration inventory unchanged.
- Exact commands run and results (local vs CI truthfully); documentation references.
- Plan status, roadmap row, registry row, closure record.

## 16. Handoff notes

This is the completion of the domain port—do not leave a temporary raw-SQL allowance for later. Keep SQL in repositories and rendering/authorization/policy in existing modules. Public output and disclosure rules are unusually sensitive: preserve every byte and guard, do not introduce caching for pricing projections, and keep the statistics cache/period-source rules exactly as shipped. Time expressions need explicit UTC/window semantics; avoid copying SQLite `datetime('now')` text into shared code. Do not implement PostgreSQL behavior, cluster task leadership, or shared health refresh here; expose clean capability/typed operations for Milestone 6 and Milestone 7. If a read really needs an index or schema change to preserve performance, stop and register a schema milestone rather than declining the query shape silently.
