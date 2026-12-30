# Public Production Milestone 35 — Bounded operator and billing summary reads

Status: implemented

Repository baseline: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; this plan requires one additive paired migration at implementation time after that head.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-35--bounded-operator-and-billing-summary-reads`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep explicit storage topology, fail-closed public gates, and truthful settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — response paths stay bounded and no capacity claim is inferred.
- `plans/001-terminology-and-domain-model.md` — keep settlement delivery, reconciliation, plan, budget, credential, and status vocabulary unchanged.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — one persistence contract, one schema manifest, paired migrations, portable shared SQL, and no SQL in handlers.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — singleton refresh runs under one fenced leader and never makes money/auth state lease-cached.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — delivery states and settlement evidence remain authoritative.
- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` — ledger/balance/reconciliation semantics remain intact.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite one connection/gate/worker stays unchanged.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime, ceiling, or capacity-claim change.

Primary class: infrastructure

## 1. Objective

Remove row-proportional N+1 reads from `/admin/users` and `/admin/plans`, and remove full-history scans from `/admin/billing` and `/api/status`. Add typed batch reads for admin pages with a constant small query count independent of the number of users/plans, and add an additive, paired-migration diagnostic read model refreshed incrementally in bounded pages by the existing fenced `billing_delivery` leader. The read model is strictly diagnostic, never authority, never repairs balances, displays explicit freshness/in-progress/unknown state, never turns unknown into zero, and preserves the existing `/api/status` JSON field names and shape (returning null counts when unavailable). No request path may scan full delivery, request, ledger, or balance history.

## 2. Why this milestone is ready

The persistence contract, schema manifest, paired SQLite/PostgreSQL migration authority, PostgreSQL generator, admin pages, billing delivery/reconciliation queries, status endpoint, and fenced `billing_delivery` task are implemented and closed through `public-production` M002–M007, M014–M018, M020–M031. Existing migration/parity/portability guards and admin/health tests provide the acceptance surface.

This milestone has no hard dependency beyond those closed milestones. Its interface dependency on M033/M034 is the existing `task_supervisor.rs` `billing_delivery` callback: M033 owns named duty phases, bounded per-duty shares, and cancellation-safe bounded work; M034 owns leader renewal/cadence and abort-on-lease-loss. M035 contributes one bounded, resumable refresh duty behind that named seam and does not alter delivery results, leader cadence, or strict financial transactions. M037 is independent: M035 only reads the ledger/balance cache and never joins or changes the write-path lock discipline. A disposable PostgreSQL service is needed for paired migration/read-compatibility tests but not representative hardware; M038 owns scale measurement.

## 3. Current implementation evidence

- `rust/src/server/dashboard/admin.rs::users_page` calls `rust/src/identity.rs::list_users` (bounded to 500), then for each user sequentially awaits billing spend preference, budget rules, credentials, stored upstream grant, and bindings, and loops through profile assignments/overrides to build `UserAdminFacts`. Per-user queries scale linearly with user count.
- `rust/src/server/dashboard/admin.rs::plans_page` calls `CommercialPlanService::list` and then awaits `CommercialPlanService::show(&plan.id)` sequentially for every plan, then loads assignments, users, and listing flags. Plan show queries scale linearly with plan count.
- `rust/src/server/dashboard/billing.rs::billing_page` calls `delivery_counts` (full aggregate over `billing_settlement_delivery`), `unbillable_request_count` (7-day `requests LEFT JOIN billing_settlements` scan), and `billing_ledger::reconciliation` (full `UNION ALL` of `billing_balance_cache` and all `billing_ledger_postings` grouped by account/bucket), in addition to bounded 200-row settlements/balances/topups and tariffs.
- `rust/src/server/health.rs::status_api` calls `billing::delivery::delivery_counts` on every request, serializing `billing.pending` and `billing.failed` as nullable numbers. The existing JSON shape has `billing.configured`, `pending`, and `failed`; no freshness field exists there.
- `rust/src/db/domains/billing_delivery.rs` owns `delivery_counts`, `list_settlements` (200 clamp), and `unbillable_request_count`; `rust/src/db/domains/billing_ledger.rs::reconciliation` returns `ReconciliationRow` deltas and repairs nothing. `rust/src/task_supervisor.rs` owns the single fenced `billing_delivery` task already used for period expiry, settlement delivery, and top-up delivery.
- Schema authority is `rust/assets/db/schema_manifest.json`; SQLite migrations end at `rust/assets/db/migrations/0090_capacity_policy.sql` and PostgreSQL generated migrations end at `rust/assets/db/postgres/091_capacity_policy.sql`. `scripts/generate_postgres_schema.py --write`/`--check` is the PostgreSQL generated-artifact owner; checksums and parity guards are mandatory for an additive paired migration.
- Existing tests include `rust/tests/on_prem_admin_ui.rs`, `rust/tests/health.rs`, `rust/tests/billing_settlement.rs`, `rust/tests/billing_ledger.rs`, `rust/tests/schema_manifest.rs`, `rust/tests/schema_manifest_postgres.rs`, `rust/tests/postgres_migrations.rs`, `rust/tests/postgres_read_compatibility.rs`, `rust/tests/persistence_contract.rs`, `rust/tests/database_compatibility.rs`, and `tests/tooling/test_postgres_sql_portability.py`. Historical M009 evidence predates the current admin/billing read-model shape and never measured these request paths.

## 4. Invariants that must not regress

- `/admin/users` and `/admin/plans` keep the same authorization, route, form fields, displayed values, ordering, error/degraded behavior, and bounded user/page limits (including the existing 500-user cap) while issuing a constant number of database operations independent of row count.
- `/api/status` keeps the same HTTP status, route, schema, and `billing` field names (`configured`, `pending`, `failed`). Missing, incomplete, failed, or stale summary data yields `null` for unavailable counts, never a fabricated zero; no new query parameter, route, header, or response field is added.
- The diagnostic read model is derived, disposable, and non-authoritative: it never decides authorization, admission, balances, settlement state, retry, provider routing, or any money outcome; it never repairs or writes ledger/balance/delivery/request rows; authoritative reads and strict financial write paths remain unchanged.
- Unknown/not-yet-computed/stale/in-progress states are explicit. Admin HTML distinguishes unknown/unavailable and stale from a real zero; summary timestamps/progress are secret-free and bounded. A failed refresh cannot publish partial totals as complete.
- The refresh runs only under the existing fenced `billing_delivery` leader, in bounded pages/work per tick with a fair bounded duty share, and never holds a transaction across network I/O or a full-history scan. Leader loss/cancellation leaves persisted progress resumable and never false success or duplicates money effects.
- Additive paired migration rules: SQLite history stays immutable; PostgreSQL baseline/checksums are generated only by `scripts/generate_postgres_schema.py --write`; schema manifest/checksums/parity/read-compatibility/portability guards pass; no SQL enters handlers; no schema change occurs outside the paired additive migration.
- Single-mode SQLite keeps its connection/gate/worker and local behavior; PostgreSQL remains explicit; multi mode uses shared schema/leader state and never falls back.
- No schema leaf/config option for refresh cadence, freshness threshold, page size, or limits; bounds are code-owned constants justified by tests/M038. No runtime/transport-ceiling/default/cap/queue/refusal/provider/route/capacity-claim change.
- The `routing-policy-capacity` M003 cap vocabulary, `providers/client_pool.rs`, and `routing.inflight_penalty` remain untouched. Existing closure records and historical evidence remain immutable.

## 5. Scope

### In scope

- Typed batch repository operations for admin user facts and commercial plan details so `users_page` and `plans_page` use a fixed number of calls regardless of the bounded row count.
- One additive paired migration (next SQLite migration and corresponding PostgreSQL generated migration/checksum/manifest updates at implementation time) for a diagnostic billing/operator summary store: refresh progress/snapshot metadata and bounded reconciliation findings, with no trigger or authoritative write change unless a parity-safe design is demonstrably better.
- A bounded resumable refresh function owned by the billing/persistence domain, invoked as one named duty inside the existing fenced `billing_delivery` callback. It scans delivery counts, the seven-day unbillable count, and reconciliation cache-vs-postings in bounded pages, accumulates partial progress, publishes only complete snapshots, and caps findings.
- Read-only repository operations for the `/admin/billing` page and `/api/status` counts; handlers no longer call full-history `delivery_counts`, `unbillable_request_count`, or `reconciliation` directly.
- Explicit freshness/in-progress/unknown rendering in admin billing (with bounded findings/truncation note) and null counts in `/api/status` when unavailable or stale.
- Tests/guards for constant admin query count, bounded refresh pages/progress/resume/failover, migration parity/compatibility, unknown/stale rendering, unchanged status shape, and no authority/repair writes.
- Architecture/database/billing/dashboard/deployment doc updates.

### Explicitly out of scope

- No change to ledger, balance cache, posting, settlement, payment, plan, budget, credential, session, or authorization writes; no new money calculation or accounting behavior.
- No change to `/api/status` schema, admin routes/forms, HTML design system, or user-visible figures beyond truthful freshness/unknown labels.
- No new external cache, Redis, queue, materialized view extension, cron/task type, or configuration leaf.
- No automatic repair of reconciliation deltas, no settlement retry semantics change, and no replacement of authoritative transaction reads.
- No runtime/ceiling/default/cap/queue/refusal/provider/capacity claim; no modification of historical M009/M020 evidence or `scripts/qualification_sbc.py`.

## 6. Required production changes

- **Batch admin user facts:** add typed repository operations (in the owning identity/billing/user-budget/personal-upstream/commercial-plan repository modules) that fetch facts for the bounded user id set in a fixed number of calls: spend preferences for member users, budget rules grouped by user, credentials grouped by user, stored upstream grants, personal-upstream bindings grouped by user, and existing profile assignment/override maps. `users_page` must issue one batch per fact class (or one fused repository operation per class) and never await per user. Preserve missing/default values, ordering, error -> `degraded("user administration unavailable")`, and the existing 500 limit.
- **Batch admin plan details:** add a typed batch plan-detail operation owned by `CommercialPlanService`/its persistence module that returns the same `show` detail for a bounded plan list in a constant number of queries; keep plan ordering, validation, limits, tariff/quota representation, listing flags, and error -> `degraded("plan administration unavailable")` unchanged. `plans_page` must not call `show` in a loop; assignments/users/listing flags stay bounded calls.
- **Diagnostic read-model schema:** add one additive paired migration at implementation time (after SQLite v90 / PostgreSQL v91 baseline; do not hardcode a version if the head has advanced when implemented). The migration creates only diagnostic summary/progress/finding storage owned by the billing read-model adapter, with keys/check constraints and indexes needed for bounded keyset page reads and bounded finding retrieval. Include all primary keys, timestamps/state fields, and truncation metadata. Update `rust/assets/db/schema_manifest.json`, SQLite checksums, PostgreSQL migration/checksum artifacts through `scripts/generate_postgres_schema.py --write`, and parity/contract/read-compatibility tests. Do not modify existing ledger/settlement/delivery tables or triggers.
- **Bounded resumable refresh:** add a typed read-model refresh operation in `rust/src/db/domains/` plus a domain owner (suggested under `rust/src/billing/`). Define code-owned page size, per-tick slice/deadline, freshness bound, and max findings. For each scan (delivery state counts, seven-day unbillable count, reconciliation cache-vs-postings), persist a resume cursor/progress and partial aggregate, process only a bounded page per tick, ignore/clean up stale cursors safely, and publish a completed snapshot only when the full pass finishes. Snapshot metadata must record start/completion database times, in-progress state, and diagnostic completeness; never publish partial totals as complete. On restart or leader change, resume from persisted progress or safely restart; a concurrent/duplicate refresh cannot double-publish or corrupt a completed snapshot. Findings are bounded rows with an explicit truncated flag and never repair anything. Design refresh reads as index-friendly keyset pages and avoid per-row N+1 database calls; test that request-path handlers never invoke the unbounded helpers.
- **Callback integration:** integrate refresh as a named duty in the existing `billing_delivery` callback in `rust/src/task_supervisor.rs`, behind the M033 named duty/bounded-share seam and under M034's leader renewal/fencing. It must not delay or starve settlement/top-up/expiry beyond its share, must honor cancellation/lease loss, and must report failure truthfully without blocking other duties. Do not add a task or schema claim.
- **Bounded read APIs and rendering:** add repository reads for the billing page and status counts that return a typed summary state: complete snapshot with database timestamp plus freshness/stale evaluation, in-progress/unknown, or failed/unavailable. `billing_page` reads only the bounded summary/findings plus its existing bounded 200-row lists/tariffs; render explicit unknown/stale/in-progress and finding-truncation states, never showing unknown as 0. `status_api` reads only the completed fresh summary; if unavailable, incomplete, or stale by the code-owned freshness bound, emit JSON `null` for `pending`/`failed` while preserving `configured` and all other fields. Keep `delivery_counts`/`unbillable_request_count`/`reconciliation` available only as repository/test diagnostics if needed, but no request handler may call their full-scan forms.
- **Tests and guards:** add a deterministic test seam/counter proving admin page query count is constant between small and maximum-size fixtures (1 user vs 500 users; one plan vs many plans) or a source-level guard plus query-count integration proof. Add large historical fixture tests showing `/admin/billing` and `/api/status` query work does not grow with total rows and no full scan occurs in the request path. Add refresh tests for bounded page work, progress/resume, completion-only publication, stale/in-progress/unknown states, failover, cancellation, bounded findings/truncation, and zero writes to authoritative accounting tables. Update the SQL portability guard and add a source guard rejecting unbounded full-scan helpers in those handlers.
- **Documentation:** update `architecture/deep-dive-billing.md`, `architecture/deep-dive-database.md`, `architecture/deep-dive-dashboard.md`, `architecture/deep-dive-deployment.md`, and `docs/deployment.md` for the diagnostic read-model lifecycle, freshness/unknown semantics, bounded admin reads, migration ownership, and no-authority/no-repair boundary.

## 7. Ordered work packages

### Work package A — Admin N+1 removal

Intent: `/admin/users` and `/admin/plans` remain responsive at the maximum bounded fixture size.

Required changes: implement typed batch fact/detail repository operations and rewrite both handlers to use constant bounded queries without loops of awaits; preserve UI/error/limits.

Acceptance evidence: page rendering tests with maximum fixtures produce identical HTML semantics/order; query-count test proves constant call count independent of row count; no raw SQL in handlers; authorization and degraded behavior unchanged.

### Work package B — Paired migration and diagnostic schema

Intent: create durable diagnostic summary/progress/finding state with one schema authority and backend parity.

Required changes: add additive paired migration after the current head; update manifest, checksums, PostgreSQL generated schema, and contract/parity/read-compatibility tests. Keep existing accounting tables/triggers unchanged.

Acceptance evidence: fresh migrate, idempotent re-run, schema-manifest introspection/parity, checksum inventory, PostgreSQL migration/generation checks, and both-backend read-compatibility tests pass. Migration is additive and reversible by code rollback without rewriting accounting data.

### Work package C — Bounded resumable refresh duty

Intent: populate truthful diagnostic summaries without a request-path scan or leader duplication.

Required changes: add read-model domain/repository operations for bounded keyset scans/progress/completion/findings; integrate a fair bounded duty behind the fenced callback seam; add freshness constants and cleanup of abandoned progress.

Acceptance evidence: barrier/step tests prove each tick performs bounded page work, progress resumes after interruption/leader change, partial scans are not published, complete snapshots are published once, findings are capped with truncation, cancellation/lease loss stops safely, and no authoritative accounting table is written.

### Work package D — Bounded read surfaces, tests, and docs

Intent: remove full-history scans from handlers and make unknown/stale states truthful.

Required changes: add bounded summary read operations; update `billing_page` and `status_api`; render unknown/stale/timeout/findings states; add source/query-count/portability/large-fixture guards and docs.

Acceptance evidence: `/api/status` shape unchanged with null when unknown/stale/in-progress; admin renders explicit labels and never zero for unknown; large-history fixture proves bounded query work; full Rust/tooling/schema/docs gates pass.

## 8. Failure, cancellation, restart, contention semantics

- A refresh failure, cancellation, or leader loss leaves persisted progress and the last completed snapshot intact; no partial result is published as complete, no authoritative accounting row is modified, and the next leader resumes or restarts the bounded scan. Task outcome is truthful and does not block delivery/expiry duties beyond the reserved share.
- If the schema/read-model tables are unavailable or corrupted, admin billing renders an explicit unavailable/degraded state and `/api/status` returns `null` counts; it never substitutes zero or a computed request-path full scan and never falls back to SQLite.
- Completed snapshots become stale when older than the code-owned freshness bound. Admin displays the snapshot timestamp and stale state; `/api/status` treats stale/in-progress/unknown as unavailable (null counts). The freshness bound is code-owned, documented, and test-pinned, never a configuration leaf.
- Multiple nodes may attempt leader-only refresh only one holds the leader; stale/cancelled work cannot publish. The read-model progress rows are diagnostic and fenced indirectly by the leader callback; strict money/auth state never depends on them.
- Existing bounded list/balance/top-up queries (200 rows) and `CommercialPlanService` plan semantics stay unchanged. User/plan batch reads preserve bounded maximum rows and error mapping. No transaction is held across network I/O; no refresh network I/O exists.
- Test synchronization uses database state/fixture barriers and bounded timeouts; no fixed sleeps infer scan progress, staleness, or leader state.

## 9. Compatibility and migration

The only schema change is additive diagnostic state created by one paired SQLite/PostgreSQL migration after the baseline head (v90 SQLite / v91 PostgreSQL at this baseline). Existing SQLite migrations/checksums remain immutable; PostgreSQL generated baseline/migrations/checksums are updated only through `scripts/generate_postgres_schema.py --write`; the schema manifest records the new head. Fresh databases and upgrades reach the same schema; parity, read-compatibility, portability, and migration idempotence/re-run guards apply. No existing table/column/trigger semantics change, so application rollback leaves unused diagnostic rows that can be ignored or removed by a later additive migration, never by rewriting history. Request/response schemas are unchanged; `/api/status` retains exact field names with nullable values, and admin HTML only gains truthful freshness/unknown labels. No configuration leaf or external dependency is introduced.

## 10. Required tests

- Admin page tests in `rust/tests/on_prem_admin_ui.rs` (or focused admin tests): maximum user/plan fixtures render equivalently; query-count/counter test proves constant bounded DB calls; authorization/CSRF/degraded messages unchanged; no await-in-user-loop/plan-loop guard.
- Status/admin billing tests in `rust/tests/health.rs`, `rust/tests/billing_settlement.rs`, and `rust/tests/on_prem_admin_ui.rs`: `/api/status` exact JSON shape with fresh counts and null for unknown/in-progress/stale; admin billing renders unknown/stale/in-progress/truncated findings explicitly and never zero; large history fixtures do not increase request-path query work or latency cardinality; bounded 200-row lists unchanged.
- Read-model tests: bounded page progress/resume, completion-only publish, interrupted/leader-change restart, duplicate/cancelled run safety, bounded findings/truncation, cleanup/age bounds, no writes to ledger/balance/delivery/request tables, and no trigger/authority changes.
- Schema tests: `rust/tests/schema_manifest.rs`, `rust/tests/schema_manifest_postgres.rs`, `rust/tests/postgres_migrations.rs`, `rust/tests/postgres_read_compatibility.rs`, `rust/tests/persistence_contract.rs`, `rust/tests/database_compatibility.rs`, and `tests/tooling/test_postgres_sql_portability.py` / `test_postgres_schema_generation.py`.
- Multi-instance/PostgreSQL tests (`rust/tests/multi_instance.rs`, `rust/tests/postgres_concurrency.rs` where environment-gated) for leader fenced refresh, resume/failover, no duplicate publication, and no full scan from handlers.
- Existing billing/ledger/payment/finalization tests remain green; synchronization uses observable state and bounded timeouts, not fixed sleeps.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test health -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test schema_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test schema_manifest_postgres -- --ignored --test-threads=1 --skip postgres_schema_manifest_case_worker --skip postgres_schema_manifest_case_cleanup
cargo test --manifest-path rust/Cargo.toml --test postgres_migrations -- --ignored --test-threads=1 --skip postgres_migrations_case_worker --skip postgres_migrations_case_cleanup
cargo test --manifest-path rust/Cargo.toml --test postgres_read_compatibility -- --ignored --test-threads=1 --skip postgres_read_compat_case_worker
cargo test --manifest-path rust/Cargo.toml --test persistence_contract -- --ignored --test-threads=1 --skip postgres_contract_case_worker
uv run python scripts/generate_postgres_schema.py --check
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Supply `EGGPOOL_TEST_POSTGRES_URL` only from the environment; no credential or URL may appear in commands, files, reports, or logs. Run Rust tests serially with `--test-threads=1`. Do not claim test commands that were not actually run.

## 12. Documentation updates

- `architecture/deep-dive-billing.md` — diagnostic summary lifecycle, bounded refresh, freshness/unknown semantics, bounded findings, and no-repair boundary.
- `architecture/deep-dive-database.md` — additive paired migration, schema authority, portable paged reads, and keyset/index constraints.
- `architecture/deep-dive-dashboard.md` — admin users/plans batch reads and admin billing unknown/stale/in-progress rendering.
- `architecture/deep-dive-deployment.md` — fenced leader refresh duty, diagnostic freshness, no request-path full scan.
- `docs/deployment.md` — operator guidance for status nulls/staleness, admin summary freshness, and no capacity guarantee.
- Preserve historical closure/evidence and accepted ADRs.

## 13. Acceptance criteria

- `/admin/users` and `/admin/plans` execute a constant bounded number of database operations independent of up to the existing maximum rows, with identical HTML semantics/order/authorization/limits and no await-per-row loop.
- `/admin/billing` and `/api/status` perform no full-history delivery/request/ledger scan on the request path. A bounded, leader-fenced, resumable refresh publishes complete diagnostic snapshots; partial/in-progress/stale/unknown states are explicit and never rendered as zero; `/api/status` JSON field names/shape are unchanged with null counts when unavailable or stale.
- The read model never authorizes, decides money, repairs, or writes authoritative accounting state; all ledger/balance/cache/settlement/payment invariants remain unchanged and authoritative paths are untouched.
- One additive paired migration with manifest/checksums/PostgreSQL generator output/parity/read-compatibility/portability evidence lands; no immutable migration is edited; no trigger or existing table semantics change.
- Refresh honors cancellation/leader loss/fair duty bounds, resumes safely, does not duplicate publication, caps findings with truncation, and uses code-owned bounds with no config leaf.
- Focused and full default/no-default Rust, Clippy, schema/migration/PostgreSQL, tooling, release-doc, and `git diff --check` gates pass; environment limits are reported truthfully.

## 14. Stop conditions

Stop and report rather than improvise if: the read model would need to become authoritative, decide a money/auth outcome, or repair balances; a bounded summary cannot be made truthful without changing `/api/status` fields, admin routes, or accounting semantics; the schema change cannot be additive/paired/generated through the approved authority; admin N+1 removal would require unbounded rows or changed page limits/UI semantics; the refresh cannot be bounded/fenced/resumable within the existing callback seam; a new scheduler/config leaf/queue/external cache appears necessary; or scope expands into M032–M034 or M036–M038 ownership.

## 15. Closure evidence required

The later closure record must include implementation commits; work-package evidence; constant admin query-count test results for small vs maximum fixtures; large-history request-path bound evidence; migration/manifest/checksum/PostgreSQL generator/parity/read-compatibility results; refresh progress/resume/failover/cancellation/no-authority-write evidence; exact `/api/status` shape/null and admin unknown/stale/in-progress rendering evidence; confirmation of unchanged accounting writes and no config/runtime/ceiling/capacity claim; full default/no-default Rust, Clippy, tooling, release-doc, and `git diff --check` results; truthful environment classification. No closure record is created by this plan.

## 16. Handoff notes

- Keep all SQL inside the persistence adapters; server handlers call typed operations only. Preserve existing error messages and authorization gates.
- The read model is diagnostic only. Never derive admission, budget, balance, settlement, or payment decisions from it and never repair reconciliation deltas.
- Prefer resumable bounded keyset pages over triggers unless a trigger-maintained design is demonstrably parity-safe and passes both-backend migration/parity/behavior tests; do not widen scope into accounting triggers.
- Coordinate the callback duty seam with M033 (bounded duty shares/cancellation) and M034 (leader renewal/abort). Do not add a second background task or task interval.
- Freshness/page-size/finding caps are code-owned and test-pinned; no configuration leaf. Keep status JSON schema exact and null unknown counts.
- Run Rust tests serially; PostgreSQL commands require an environment-supplied disposable URL. Never include credentials, raw bodies, prompts, or cache keys in plans, reports, logs, or docs.
