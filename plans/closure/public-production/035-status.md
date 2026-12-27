# Public Production Milestone 035 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/035-bounded-operator-and-billing-summary-reads.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-35--bounded-operator-and-billing-summary-reads`

Repository baseline reviewed: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), baseline schema head v90 SQLite and v91 PostgreSQL; this milestone advances the logical schema head to v91 SQLite and PostgreSQL migration version 92 through one additive paired migration.

Implementation commits or pull requests:

- Working-tree change set against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` — adds constant-query batched admin user/plan reads, one additive paired diagnostic migration (SQLite v91 / PostgreSQL v92), six typed diagnostic operations, a bounded resumable fenced summary refresh duty, bounded diagnostic reads and explicit unknown/stale/in-progress rendering for operator billing and status, tests, documentation, plan, roadmap, registry, and this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 035 is closed. `/admin/users` and `/admin/plans` no longer issue per-row awaits: `load_users_admin_data` and `load_plans_admin_data` call typed batch repository operations for spend preferences, budget rules, credentials, stored upstream grants, bindings, and plan details, keeping a constant number of database operations independent of the bounded row count while preserving authorization, ordering, limits, error mapping, and rendered values. `/admin/billing` and `/api/status` no longer run full-history delivery, unbillable-request, or reconciliation scans: one additive paired migration (`rust/assets/db/migrations/0091_billing_diagnostic.sql` / generated `rust/assets/db/postgres/092_billing_diagnostic.sql`) creates four derived diagnostic tables with no triggers and no change to authoritative accounting tables or history. A bounded, resumable refresh duty inside the existing fenced `billing_delivery` callback advances at most one keyset page per tick, publishes only complete snapshots, caps findings with an explicit truncation flag, and never repairs or authorizes anything. Operator billing renders unknown, in-progress, and stale states explicitly and never substitutes zero; `/api/status` keeps its exact JSON keys and emits `null` unavailable counts only from a fresh complete snapshot. Focused, disposable-PostgreSQL, full serial Rust, and documentation/tooling gates pass.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Admin user and plan pages issue a constant number of bounded database operations with unchanged behavior | `rust/src/server/dashboard/admin.rs:382`, `rust/src/server/dashboard/admin.rs:398`, `rust/src/server/dashboard/admin.rs:1713`, `rust/src/db/domains/commercial_plan.rs:288`, `rust/src/db/domains/identity.rs:815`, `rust/src/db/domains/user_budget.rs:457`, `rust/src/db/domains/personal_upstream.rs:361`, `rust/src/db/domains/personal_upstream.rs:383`, `rust/src/server/dashboard/tests.rs:2404`, `rust/src/server/dashboard/tests.rs:2500`, `rust/src/server/dashboard/tests.rs:2580` | pass | Batch loaders issue one grouped read per fact class; tests prove constant database call counts for small and maximum fixtures, unchanged render order and limits, and source guards against awaiting per user or per plan; authorization, degraded messages, and the 500-user bound remain unchanged. |
| One additive paired diagnostic migration under the schema authority with no authoritative table or trigger change | `rust/assets/db/migrations/0091_billing_diagnostic.sql:8`, `rust/assets/db/postgres/092_billing_diagnostic.sql:1`, `rust/assets/db/schema_manifest.json:834`, `rust/assets/db/migrations/checksums.json:93`, `rust/assets/db/postgres/checksums.json:8`, `rust/tests/schema_manifest.rs:26`, `rust/tests/postgres_migrations.rs:442`, `rust/tests/persistence_contract.rs:2255`, `rust/tests/persistence_contract.rs:2301` | pass | Migration creates only `billing_diagnostic_refresh`, `billing_diagnostic_progress`, `billing_diagnostic_findings`, and `billing_diagnostic_snapshot` with checks and indexes; SQLite head is v91 (91 migrations), PostgreSQL baseline upgrade reaches v92, the manifest matches live SQLite, and the operation catalog includes the six new diagnostic operations (113 total M004+ operations). |
| Bounded resumable refresh runs only under the fenced leader, advances bounded pages, resumes, and publishes complete snapshots only | `rust/src/billing/summary.rs:21`, `rust/src/billing/summary.rs:82`, `rust/src/db/domains/billing_diagnostic.rs:304`, `rust/src/db/domains/billing_diagnostic.rs:408`, `rust/src/db/domains/billing_diagnostic.rs:501`, `rust/src/db/domains/billing_diagnostic.rs:574`, `rust/src/db/domains/billing_diagnostic.rs:663`, `rust/src/db/domains/billing_diagnostic.rs:777`, `rust/src/task_supervisor.rs:155`, `rust/tests/billing_diagnostic.rs:196`, `rust/tests/billing_diagnostic.rs:280`, `rust/tests/billing_diagnostic.rs:319`, `rust/tests/billing_diagnostic.rs:366` | pass | Code-owned page size 256, max findings 16, freshness 300 s, abandon 300 s, and three scans; tests prove bounded page progress with complete-only publication, seven-day unbillable window anchored to pass start, capped findings with no repair writes, stale-pass abandon/resume fencing, and leader-only invocation with the 10 s duty share. |
| Request paths read only bounded diagnostic state and explicit unknown/in-progress/stale labels; `/api/status` shape is unchanged with null unavailable counts | `rust/src/billing/summary.rs:39`, `rust/src/billing/summary.rs:55`, `rust/src/billing/summary.rs:67`, `rust/src/server/dashboard/billing.rs:205`, `rust/src/server/dashboard/render/billing.rs:82`, `rust/src/server/dashboard/render/billing.rs:112`, `rust/src/server/dashboard/render/billing.rs:121`, `rust/src/server/health.rs:508`, `rust/src/server/health.rs:515`, `rust/src/server/dashboard/tests.rs:2172`, `rust/src/server/dashboard/tests.rs:2304`, `rust/tests/billing_diagnostic.rs:445`, `rust/tests/billing_diagnostic.rs:526`, `rust/tests/billing_diagnostic.rs:609`, `rust/tests/billing_diagnostic.rs:693` | pass | Tests prove unknown, in-progress, stale, and fresh summary states never substitute zero, missing diagnostic tables read as error/unavailable rather than zero, `/api/status` keeps its keys with null unavailable counts, large history does not grow request-path query work, and handlers never call the full-history scan helpers. |
| The read model is derived and non-authoritative and never repairs or decides money/auth | `rust/src/db/domains/billing_diagnostic.rs:61`, `rust/tests/billing_diagnostic.rs:319`, `architecture/deep-dive-billing.md:589` | pass | Diagnostic operations are separate typed operations over derived tables; reconciliation findings report deltas only; tests assert zero writes to authoritative accounting tables and no repair action. |
| Documentation covers the diagnostic lifecycle, freshness/unknown semantics, bounded admin reads, migration ownership, and no-authority boundary | `architecture/deep-dive-billing.md:176`, `architecture/deep-dive-billing.md:495`, `architecture/deep-dive-database.md:589`, `architecture/deep-dive-dashboard.md:187`, `architecture/deep-dive-deployment.md:78`, `docs/deployment.md:1482`, `docs/deployment.md:1568` | pass | Documents state constant admin queries, the additive paired migration, bounded fenced refresh, explicit operator labels, status null semantics, and the no-repair/no-authority boundary. |
| Plan, roadmap, registry, and closure citation guard agree | `plans/implementation/public-production/035-bounded-operator-and-billing-summary-reads.md:3`, `plans/subsystems/public-production-roadmap.md:2226`, `plans/registry.md:494`, `tests/tooling/test_closure_record_citations.py` | pass | The plan declares implemented; roadmap and registry record public-production M035 closed with this closure link; this record is registered in the closure citation guard. |
| Verification gates pass | Section 4 below | pass | Format, strict Clippy default and no-default, no-default check, full serial workspace suite, focused diagnostic tests, disposable PostgreSQL migration/manifest/read-compatibility/contract/concurrency suites, Ruff, Pyright, tooling pytest, release-doc validation, and diff checks pass. PostgreSQL results are labelled disposable/local. |
| No out-of-scope schema, configuration, route, runtime, or capacity-claim change | Section 4 commands and diff checks against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` | pass | Only the additive paired diagnostic migration and its manifest/checksum/generated artifacts changed; no existing table/column/trigger semantics, configuration leaf, route, field, money policy, runtime/ceiling, or capacity claim changed. |

## 3. Production implementation evidence

- `rust/assets/db/migrations/0091_billing_diagnostic.sql` and generated `rust/assets/db/postgres/092_billing_diagnostic.sql`: create the four derived diagnostic tables with primary keys, check constraints, freshness/progress metadata, bounded finding rows, and snapshot truncation metadata; no triggers and no changes to ledger, balance, settlement, delivery, request, or plan tables. Schema manifest, SQLite checksums, PostgreSQL checksums, migration tests, and reflection counts are updated to the v91/v92 head.
- `rust/src/db/domains/billing_diagnostic.rs`: new domain owner with six typed operations and operation specs for reading the summary, starting/resuming a pass, advancing delivery, unbillable, and reconciliation keyset pages, and publishing a complete snapshot; `rust/src/db/domains/mod.rs` and `rust/src/db/operation_catalog.rs` register the domain; `rust/tests/persistence_contract.rs` expects 113 operations.
- `rust/src/billing/summary.rs`: owns code-owned bounds (256-row pages, 16 findings, 300 s freshness, 300 s abandon, three scans), `load_summary`, fresh-complete count projection, `status_billing_counts`, and `refresh_bounded` that advances one bounded page per call within the duty budget.
- `rust/src/task_supervisor.rs`: adds the named `DiagnosticSummary` duty with a 10 s share inside the 60 s billing callback allocation and invokes `billing::summary::refresh_bounded` under the existing fenced leader.
- `rust/src/db/domains/commercial_plan.rs`, `rust/src/db/domains/identity.rs`, `rust/src/db/domains/user_budget.rs`, `rust/src/db/domains/personal_upstream.rs`, and `rust/src/db/domains/billing_payments.rs`: add grouped batch admin reads for plan details, user credentials, budget rules, stored upstream grants, bindings, and spend preferences.
- `rust/src/server/dashboard/admin.rs`: replaces per-user and per-plan awaits with `load_users_admin_data` and `load_plans_admin_data` issuing constant grouped reads while preserving render values, order, authorization, error mapping, and limits.
- `rust/src/server/dashboard/billing.rs`, `rust/src/server/dashboard/render/billing.rs`, and `rust/src/server/health.rs`: read only the bounded diagnostic summary, render explicit unavailable/in-progress/stale/truncation states without zero substitution, and keep `/api/status` keys exact with null unavailable counts.
- `rust/tests/billing_diagnostic.rs`: eight tests cover bounded page progress and complete-only publication, fixed seven-day unbillable window, capped non-repair findings, stale-pass abandon/resume fencing, freshness/unknown/in-progress states, missing-table error handling, exact status shape with nulls, and large-history constant request-path work.
- `rust/src/server/dashboard/tests.rs`: adds state-rendering, no-full-scan source guard, constant database call count tests for user and plan loaders, and no per-row await guards.
- `architecture/deep-dive-billing.md`, `architecture/deep-dive-database.md`, `architecture/deep-dive-dashboard.md`, `architecture/deep-dive-deployment.md`, and `docs/deployment.md`: document the diagnostic lifecycle, migration ownership, admin batch reads, freshness/unknown semantics, and no-authority/no-repair boundary.
- `plans/implementation/public-production/035-bounded-operator-and-billing-summary-reads.md`, `plans/subsystems/public-production-roadmap.md`, and `plans/registry.md`: record implementation and closure; `tests/tooling/test_closure_record_citations.py` registers this record.

Not implemented by this milestone: changes to ledger, balance-cache, posting, settlement, payment, plan, budget, credential, session, or authorization writes; automatic reconciliation repair; new routes, response fields, HTML design system, external cache, queue, scheduler, or configuration leaf; runtime/transport-ceiling/capacity claims; or representative large-fixture measurement (owned by M038).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_diagnostic -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --ignored --test-threads=1 --skip postgres_migrations_case_worker --skip postgres_migrations_case_cleanup
cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --ignored --test-threads=1 --skip postgres_schema_manifest_case_worker --skip postgres_schema_manifest_case_cleanup
cargo test --manifest-path rust/Cargo.toml --test postgres_read_compatibility -- --ignored --test-threads=1 --skip postgres_read_compat_case_worker
cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --ignored --test-threads=1 --skip postgres_contract_case_worker
cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Full serial Rust workspace suite: pass — 2,345 passed, 0 failed, 70 ignored across 140 test binaries; exit code 0 (includes the dashboard constant-query, diagnostic-state, schema-manifest, admin, health, and migration suites).
- Focused diagnostic integration tests: pass — `billing_diagnostic` 8 passed, 0 failed, 2.05s.
- Disposable PostgreSQL `postgres_concurrency` URL-gated suite: pass — 15 passed, 0 failed, 1 worker helper filtered out, 5.48s, including the concurrent diagnostic refresh case.
- Disposable PostgreSQL migration suite: pass — 7 passed, 0 failed, 3 filtered out, 2.83s (including existing-v87 upgrade through v92 and diagnostic object assertions).
- Disposable PostgreSQL schema-manifest suite: pass — 2 passed, 0 failed, 2 filtered out, 0.77s.
- Disposable PostgreSQL read-compatibility suite: pass — 1 passed, 0 failed, 2 filtered out, 0.68s.
- Disposable PostgreSQL persistence-contract ignored suite: pass — 1 passed, 0 failed, 12 filtered out, 9.93s.
- Full ignored `multi_instance` PostgreSQL suite: pass — 22 passed, 0 failed, 0 ignored, 145.27s against disposable local PostgreSQL; the pre-existing cleanup wait in `wait_for_capacity_rows` at `rust/tests/multi_instance.rs:421` was bounded at 90 seconds instead of 30 so it exceeds the code-owned 60-second maintenance prune interval, with no production-code change..
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, `uv run pyright scripts/`, `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`, `uv run python scripts/validate_release_docs.py`: pass — Ruff format/check clean (126 files already formatted), Pyright 0 errors / 0 warnings, full tooling pytest 749 passed / 1 skipped in 155.98s (including the closure citation guard and capacity-audit tests), release-document validation pass (7 documents checked)..
- `git diff --check`: pass.
- Historical preservation: no change to closed M001–M031 closure records, accepted ADRs, retained M009/M020 evidence, or `scripts/qualification_sbc.py`.
- Environment classification: the PostgreSQL service used for these results is a disposable local macOS PostgreSQL instance addressed only through `EGGPOOL_TEST_POSTGRES_URL`; it is not representative Linux hardware and no representative capacity evidence is claimed.

## 5. Invariant review

- **Admin pages:** `/admin/users` and `/admin/plans` preserve authorization, routes, form fields, displayed values, ordering, degraded error mapping, limits (including the 500-user bound), and no raw SQL in handlers, while issuing constant grouped reads independent of row count.
- **Status surface:** `/api/status` keeps its HTTP status, route, schema, and `billing.configured`/`pending`/`failed` keys; missing, incomplete, failed, or stale summary data yields `null` for unavailable counts, never a fabricated zero; no query parameter, header, or new field was added.
- **Diagnostic non-authority:** the four diagnostic tables are derived, disposable, and non-authoritative; they never decide authorization, admission, balances, settlement state, retry, routing, or any money outcome, never repair ledger/balance/delivery/request rows, and never alter authoritative strict financial transactions.
- **Truthful states:** unknown, not-yet-computed, in-progress, stale, failed, and truncated finding states are explicit in admin HTML; a failed or partial refresh cannot publish partial totals as complete; snapshot timestamps/progress are secret-free and bounded.
- **Bounded fenced refresh:** refresh runs only under the existing fenced `billing_delivery` leader, advances one bounded page per tick within a reserved fair duty share, resumes from persisted progress or safely restarts after interruption, and never holds a transaction across network I/O or scans full history in the request path.
- **Migration authority:** SQLite history remains immutable; PostgreSQL migrations/baseline/checksums are generated only through the schema generator; manifest, parity, read-compatibility, and portability guards pass; no SQL enters handlers; no existing table or trigger semantics changed.
- **Single mode and scope:** SQLite keeps its connection/gate/worker and local behavior; PostgreSQL remains explicit; no configuration leaf for refresh cadence/page size/freshness/limits, no runtime/transport-ceiling/default/cap/queue/refusal/provider/route/capacity-claim change, and `providers/client_pool.rs` plus `routing.inflight_penalty` remain untouched.

## 6. Failure and recovery review

- A refresh failure, cancellation, or leader loss leaves persisted progress and the last completed snapshot intact; no partial result is published as complete, no authoritative accounting row is modified, and the next leader resumes or restarts the bounded scan. Task outcome stays truthful and other duties keep their shares.
- If diagnostic tables are missing or unavailable, admin billing renders an explicit unavailable state and `/api/status` reports `null` counts; it never substitutes zero, falls back to a request-path full scan, or falls back to SQLite.
- Completed snapshots become stale after the code-owned 300-second freshness bound; admin displays the snapshot timestamp and stale state, while `/api/status` treats stale, in-progress, or unknown as unavailable.
- Stale or abandoned passes are fenced by pass identity and abandon age; a duplicate or cancelled refresher cannot double-publish or corrupt a completed snapshot because publication requires a complete pass under the leader serialization.
- Existing bounded 200-row lists, balances, top-ups, tariffs, and plan semantics are unchanged; batch admin reads keep their bounded maximum rows and error mapping, and no transaction spans network I/O.

## 7. Migration and compatibility review

The only schema change is one additive paired migration after the baseline head: SQLite `0091_billing_diagnostic.sql` (version 91) and generated PostgreSQL `092_billing_diagnostic.sql` (version 92). Existing SQLite migrations/checksums remain immutable; the PostgreSQL baseline remains the frozen v87–v91 baseline and the new migration is generated only by `scripts/generate_postgres_schema.py --write`; the schema manifest records the four new tables and the generator/parity/portability/read-compatibility guards pass. Fresh databases and upgrades reach the same schema; migration re-run is a no-op; version-ahead and checksum mismatch refusal are preserved. No existing table, column, trigger, or accounting row is rewritten, so application rollback leaves unused diagnostic rows that can be ignored without data loss. Request/response schemas are unchanged; `/api/status` keeps exact field names with nullable values, and admin HTML gains only truthful freshness/unknown labels. No configuration leaf or external dependency is introduced.

## 8. Security review

- Admin authorization, CSRF handling, session boundaries, and member/operator separation are unchanged; batch reads use the same authenticated handlers and typed persistence operations, with no raw SQL in handlers.
- The diagnostic read model exposes only bounded secret-free counts, timestamps, progress, and reconciliation deltas; it never contains credentials, tokens, prompts, request bodies, or cache keys, and it never authorizes or decides a money outcome.
- Existing recovery-failure degradation, bounded error bodies, and secret-free diagnostics remain; missing diagnostic tables fail closed to unavailable/null rather than silently zeroing figures.
- PostgreSQL test access is supplied only through an environment variable and never embedded in a command, file, or output.

## 9. Documentation and operations

- `architecture/deep-dive-billing.md` documents the diagnostic lifecycle, bounded refresh, freshness/unknown semantics, bounded findings, migration table inventory, and no-repair boundary.
- `architecture/deep-dive-database.md` documents the additive paired migration, schema head, schema authority, portable paged reads, and keyset/index constraints.
- `architecture/deep-dive-dashboard.md` documents admin users/plans batch reads and admin billing unknown/stale/in-progress rendering.
- `architecture/deep-dive-deployment.md` and `docs/deployment.md` document the fenced leader refresh duty, diagnostic freshness, status null semantics, and no request-path full scan or capacity guarantee.
- `plans/implementation/public-production/035-bounded-operator-and-billing-summary-reads.md` declares implemented; the roadmap and registry record public-production M035 closed; `tests/tooling/test_closure_record_citations.py` registers this record.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The PostgreSQL evidence was produced on a disposable local macOS PostgreSQL instance rather than representative Linux hardware. | Migration parity, diagnostics, and concurrency correctness are verified, but no representative large-fixture or cross-surface timing measure exists for this change on this host. | Run the M038 representative current-HEAD qualification on representative Linux hardware with a real PostgreSQL service when available. |
| low | M038 remains blocked, so no representative current-HEAD large-history or refresh-duty measurement is retained. | No capacity or latency claim is published for admin or status paths; historical M009/M020 evidence remains unchanged. | Complete M038 representative execution after prerequisites are available; any ceiling change requires fresh evidence and a separate accepted ADR. |

No critical or high finding is open. No corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M035 is implemented and closed: admin user/plan pages use constant grouped batch reads, one additive paired migration creates the derived billing diagnostic store at SQLite v91 / PostgreSQL v92, a bounded resumable fenced refresh duty maintains complete snapshots with capped non-repair findings, and admin billing plus `/api/status` read only bounded diagnostic state with explicit unknown/in-progress/stale labels and null unavailable counts. Focused, disposable-PostgreSQL, full serial Rust, and tooling/documentation gates pass. No existing accounting semantics, configuration, route, field, runtime, transport-ceiling, or capacity claim changed. M032–M034 and M036–M037 are closed through their own records; M038 remains blocked on representative Linux hardware and a real PostgreSQL service.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/035-bounded-operator-and-billing-summary-reads.md` declares implemented.
- `plans/subsystems/public-production-roadmap.md` marks public-production M035 closed with this closure link and adds the M032–M037 closure note.
- `plans/registry.md` records public-production M035 as implemented/closed with this closure link and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
