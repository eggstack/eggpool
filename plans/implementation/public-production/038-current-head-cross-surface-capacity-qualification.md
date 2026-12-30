# Public Production Milestone 38 — Current-HEAD cross-surface capacity qualification

Status: blocked

Repository baseline: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-38--current-head-cross-surface-capacity-qualification`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep explicit storage topology, fail-closed public gates, and truthful settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — capacity and latency remain evidence-gated measurement facts, not inferred guarantees.
- `plans/000-long-term-specification.md#6-non-goals` — no second routing/coordinator stack, no hosted control plane, and no automatic runtime change.
- `plans/001-terminology-and-domain-model.md` — keep admission, principal, settlement, ledger, leader lease, qualification, and serving-envelope vocabulary unchanged.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` — capacity facts require evidence and a stated measurement boundary.
- Accepted: `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime or transport-ceiling change follows from this evidence; any change needs fresh comparison and a separate accepted decision.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — qualification drives the shipped persistence contract and never introduces a qualification-only backend or SQL path.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — multi-instance runs use the shipped fenced shared PostgreSQL coordination path; monetary and authorization state is never lease-cached.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` and `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` — settlement, prepaid balance, plan allowance, and operator payment-boundary semantics remain authoritative during load and failure audits.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite remains the local single-gate baseline; PostgreSQL is explicit only.

Primary class: infrastructure

## 1. Objective

On a representative Linux host with a real PostgreSQL service, qualify the current final repository HEAD across the public serving, admission coordination, settlement and top-up delivery, operator and billing summary reads, public site, authentication, and financial write surfaces with the shipped runtime, transport ceilings, configuration defaults, and fenced multi-instance coordination. Extend only the non-shipping qualification tooling with a new clearly labelled capacity-audit mode while preserving the existing 51-cell `--run-matrix` contract, `--functional-only` and `--m008-reproduction` modes, historical M009/M020 evidence, and `scripts/qualification_sbc.py`. Produce sanitized machine-readable evidence, correctness audits, explicit unmeasured surfaces, and operator-facing limits; claim no capacity envelope broader than the measured host, database, topology, network, and workloads.

This milestone changes no production code, schema, migration, configuration leaf, runtime flavour, transport ceiling, provider fan-in, admission or rate default, cap vocabulary, queue, refusal, route, protocol, or public figure. If the evidence suggests any such change, stop and route it to a separate accepted decision under `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`.

## 2. Why this milestone is ready

It is not ready for handoff. Two blockers are hard:

- `public-production` M032–M037 are not implemented or closed at this baseline. Their shared-admission lock scope, concurrent settlement/top-up drain, bounded leader failover, bounded operator/billing reads, shared authentication throttle and hash-worker bounds, and financial write-path lock consolidation must land and close first so the qualification measures the corrected code rather than the audited bottlenecks.
- The representative Linux host and a real PostgreSQL service must be provided by the operator. A developer or virtualized host and a disposable local PostgreSQL smoke are functional-only evidence and cannot close this milestone.

There is no other hard dependency. M032–M037 are expected to close independently on the closed M001–M031 baseline and accepted ADRs; once they close, the existing qualification runner, fixtures, sanitization/validation path, matrix contract, and PostgreSQL test infrastructure provide the stable interfaces for this extension.

## 3. Current implementation evidence

- `scripts/qualification_public_scale.py` already implements three modes: `--functional-only`, `--run-matrix`, and `--m008-reproduction`. The matrix has 51 cells across SQLite single, PostgreSQL single, and PostgreSQL multi at 64, 256, and 1,024 client concurrency with finite and paced-stream workloads and failure scenarios. The default output root is `artifacts/qualification/public-production-m009`; the report schema is `qualification-public-scale.v1`, with fail-closed report validation and secret/secret-shaped sanitization. `tests/tooling/test_qualification_public_scale.py` pins the 51-cell contract and functional-only labeling. `scripts/qualification_sbc.py` is the sole physical-SBC runner and must not be edited.
- `tests/tooling/fixtures/qualification/` owns the shipped qualification fixtures. Historical M009 evidence under `artifacts/qualification/public-production-m009/README.md` records the representative Linux host (Linux `6.8.0-149-generic`, x86_64, 16 logical CPUs, 16 GB memory, PostgreSQL 16.16, loopback topology) and final binary `5ca697214a45d005d0d08c905f1a5cabfb8bb3a043042adcc7fd21e033f7b35e` (size `77986392`). That evidence is historical and is not a current-HEAD measurement.
- Historical M009 and M020 raw facts are retained as binding limits, not a capacity guarantee: SQLite single cells reached all-200 results at roughly 99.853–314.181 rps; PostgreSQL single cells showed about 53–70 rps with approximately 5-second pool waits and `500` outcomes at high concurrency/paced cells; multi-instance cells showed about 11.385–37.856 rps with `500`/`503` degradation, p99 latency up to 30,030.267 ms, and maximum pool wait near 5,044 ms; all correctness audits passed and pending requests converged within about 2.027 s. `public-production` M020's final release binary rerun recorded paced 1,024-client all-200 at 410.361 rps and 1,025-client `200:1024, none:1`, with zero pending requests/reservations/splits and leadership failover taking 299.862 s. The 299.862 s failover is the historical M034 motivation; no current-HEAD measurement exists.
- The capacity audit at baseline `a04f3576` found unresolved production bottlenecks owned by M032–M037: global shared fairness and raw-body locks in `rust/src/db/domains/coordination.rs`; fixed hash-worker concurrency and shared Argon2 permit waits in `rust/src/identity.rs`; sequential settlement/top-up delivery and a 300 s leader TTL with 60 s renewal in `rust/src/billing/delivery.rs`, `rust/src/task_supervisor.rs`, and `rust/src/coordination/mod.rs`; linear/N+1 and full-aggregate operator/billing reads in `rust/src/server/dashboard/admin.rs`, `rust/src/server/dashboard/billing.rs`, `rust/src/server/health.rs`, and `rust/src/db/domains/billing_delivery.rs`; and repeated account/settings/bucket locks inside financial transactions in `rust/src/db/domains/billing_ledger.rs` and `billing_payments.rs`. Those plans are the only authorized production changes before this qualification runs.
- The public admin, authentication, payment, public-site, and soak surfaces have no current-HEAD representative-host measurement. `rust/src/deployment.rs` records public prerequisites (enabled provider physical fan-in at least 64, provider pool timeout at most 10 s, at least one positive admission rate); the illustrative `declared_capacity_scenario` is not a measurement. Public defaults, raw-body limits, database pool defaults, and transport ceilings remain unchanged.
- The qualification runner has no cross-surface capacity-audit mode, no current-HEAD admin/auth/payment/public-surface scenarios, and no report schema that combines admission, delivery, read-model, authentication, financial, and failure-audit facts. Existing `--run-matrix` outputs and historical artifact paths must remain byte-compatible in shape; a new opt-in mode and report schema are additive.

## 4. Invariants that must not regress

- No shipped production behavior changes in this milestone: no runtime/transport-ceiling change, no provider fan-in or admission/rate/raw-body default change, no cap vocabulary or queue/refusal change, no route/status/header/protocol/public-figure change, and no schema/migration/configuration change. Any such proposal stops this plan.
- Measurement uses the shipped release binary and production configuration path. No qualification-only server branch, second coordinator/routing stack, SQLite fallback, or synthetic result path is added. The runner drives the exact commit and binary it records.
- The existing 51-cell matrix contract, its cell IDs and dispositions, `--functional-only` and `--m008-reproduction` behavior, and their existing output paths/schema remain intact. The new capacity-audit mode is additive and clearly versioned; existing tests must not be weakened.
- Strict monetary and authorization correctness gates every load result: no double-spend, lost or duplicate settlement, duplicate ledger posting, unauthorized admission, silent balance-cache divergence, duplicate leader duty, stranded active reservation/split, or unpaid/duplicated top-up may be masked by throughput measurements. A correctness-audit failure invalidates the associated capacity fact.
- Multi-instance correctness remains fenced by database-time node/leader leases and epochs; monetary/auth state is never lease-cached. Node loss, leader loss, cancellation, database outage, and slow providers fail closed and converge within bounded windows.
- Every report is sanitized and bounded before write and fails closed if sanitization or validation cannot be proven. No DSN, credential, token, cookie, password, prompt, request/response body, raw client address, upstream account identifier, or provider payload enters a report, log, or artifact. Environment variable names may be named; values must never be recorded. Reports carry commit, binary SHA-256/size, fixture SHA-256, host/OS/kernel/CPU/memory, PostgreSQL version and non-secret configuration class, topology/node count, workload/concurrency/window, observed facts, correctness audits, and explicit unmeasured surfaces. No figure may be fabricated or inferred for an unmeasured surface; missing is not zero.
- A developer/virtualized host, loopback SQLite run, or `--functional-only` smoke is never `qualification_evidence: true` and never supports a capacity claim. Only a representative Linux host with a real PostgreSQL service produces `qualification_evidence: true`; the runner must set and validate that class automatically, not trust a caller flag.
- Correctness synchronization uses observable fixture/lease/database boundaries with bounded timeouts, never fixed millisecond sleeps or yield-count loops to establish state transitions. A measurement/stabilization window is recorded as a measurement window only.
- Historical M009/M020 artifacts, closure records, accepted ADRs, and `scripts/qualification_sbc.py` remain unchanged. No closure record is written until the representative run and audits actually pass.

## 5. Scope

### In scope

- Add an explicitly labelled `--capacity-audit` mode to `scripts/qualification_public_scale.py` (mutually exclusive with existing modes), with a versioned report schema such as `qualification-public-production-capacity.v1`, shared fail-closed sanitization/validation, default output under `artifacts/qualification/public-production-m038/`, and clear representative-vs-functional classification.
- Add bounded cross-surface fixtures and scenario execution for: the existing 51-cell matrix at final HEAD; shared admission fairness/raw-body/capacity-permit contention with hot and distinct principals and node-lease loss; settlement/top-up backlog drain with slow receivers, terminal failure, and leader failover inside the M034 60 s TTL bound; operator/billing summary reads with large fixtures, constant query-count expectations, and complete/stale/unknown summary behavior; public site/directory/model/comparison/statistics surfaces under load; login/registration/personal-token throttle bursts, unknown-user hash timing, Argon2 worker saturation, and current-thread responsiveness; and same-account/different-account financial concurrency, plan expiry/adjustment, payment replay, ledger/balance-cache integrity, and reconciliation.
- Add machine-readable correctness audits and scenario-level query/wait/freshness/failover facts to the report, with explicit unmeasured surfaces and a fail-closed gate that withholds capacity facts when an audit fails.
- Extend tooling tests for the new mode, schema, sanitizer, no-secret rules, representative classification, correctness gate, compatibility with existing modes, and unchanged 51-cell contract.
- Execute the 51-cell matrix and the capacity-audit scenarios on the representative Linux host against a real PostgreSQL service at the final commit, retain sanitized reports plus an evidence index under `artifacts/qualification/public-production-m038/`, and record the measured limits, workload/topology envelope, and unmeasured surfaces in operator documentation.
- Produce the later closure record from actual commands/results and update the roadmap/registry as the plan lifecycle requires.

### Explicitly out of scope

- Any production code, schema, migration, checksum, configuration leaf, dependency, runtime, transport ceiling, provider, cap/queue/refusal, route, protocol, public figure, settlement-policy, or capacity-claim change.
- Fixing M032–M037 defects in this plan; if qualification exposes a defect, stop and route a bounded corrective plan instead of patching production inside an evidence milestone.
- Rerunning or rewriting historical M009/M020 evidence, closing M008's immutable conditional record, changing `scripts/qualification_sbc.py`, or adding a physical-SBC claim.
- Hosted CI claims, developer/virtualized-host capacity claims, fleet extrapolation beyond measured hardware/database/network/topology, or a public SLA.
- Adding a second qualification runner, a qualification-only server path, a new coordination service, or a new external dependency for the repository.

## 6. Required production changes

No production code, schema, migration, checksum, configuration leaf, protocol, route, dependency, runtime, transport ceiling, provider, or billing-policy change. The only repository changes are non-shipping tooling under `scripts/qualification_public_scale.py`, fixtures/tests under `tests/tooling/`, new retained evidence under `artifacts/qualification/public-production-m038/`, documentation, and planning/closure records. `scripts/qualification_sbc.py` and `scripts/qualification_public_candidate_comparison.py` are not modified to carry this milestone.

Tooling ownership constraints:

- Keep the existing matrix/report builders and 51-cell contract as the single source for `--run-matrix`; add the new mode through the existing sanitization/report-validation boundary rather than a parallel unvalidated writer. A shared report envelope may carry the new `scenario`/`surface` sections, but existing mode fields and default paths must not change.
- The runner must classify representative evidence from observed host/platform facts (representative Linux hardware and real PostgreSQL service) and recorded binary/commit identity; caller input cannot force `qualification_evidence: true` on a non-representative host or with a missing database. Functional-only outputs remain `functional_only` / `qualification_evidence: false`.
- The runner must supervise children with bounded teardown, reap every child, fail closed on timeout/signal/cleanup failure, and never write a successful report when a child, database check, or correctness audit fails. Sanitization/validation failure is a hard failure with no partial/raw fallback file.
- Scenario traffic must stay behind the shipped admission/network boundary and must not weaken authentication, CSRF, lease fencing, rate limits, capacity caps, raw-body limits, or secret redaction for measurement convenience. Use loopback or an isolated representative-host network with no external provider credentials; provider behavior is the existing controlled fixture/local upstream path.

## 7. Ordered work packages

### Work package A — Capacity-audit mode, report schema, sanitizer, and compatibility tests

Intent: add the additive non-shipping runner mode and prove existing modes and historical contracts are unchanged.

Required changes:

- Extend `scripts/qualification_public_scale.py` with the mutually exclusive `--capacity-audit` mode, a versioned schema (`qualification-public-production-capacity.v1` or documented equivalent), explicit representative/functional classification, default output root `artifacts/qualification/public-production-m038`, and scenario selection only as bounded additive options if needed. Do not alter existing mode defaults or `qualification-public-scale.v1` validation.
- Reuse/extend the existing sanitization and report-validation path so every nested scenario/section is bounded, typed, secret-free, and validated before write. Reject unknown/incomplete facts and fail closed on sanitizer failure.
- Add a report-level correctness-gate outcome per scenario; an audit failure marks the scenario failed and withholds capacity facts rather than recording a passing throughput number.
- Extend `tests/tooling/test_qualification_public_scale.py` with focused tests for mutual exclusion, new schema/shape, representative classification (including rejection of developer/functional/DB-missing cases), sanitization/no-secret assertions, unmeasured-not-zero handling, correctness-gate failure, default outputs, and unchanged existing `--functional-only`, `--run-matrix`, and `--m008-reproduction` contracts.

Acceptance evidence: focused tooling tests pass on baseline-like fixtures; existing 51-cell list/order/dispositions and historical default output behavior are unchanged; invalid/hostile report inputs are rejected without writing raw data.

### Work package B — Cross-surface scenarios, fixtures, and correctness audits

Intent: make every production surface named by the capacity audit measurable with the shipped runtime and auditable correctness facts.

Required changes:

- Add bounded fixtures under `tests/tooling/fixtures/qualification/` (or a dedicated m038 subdirectory) for large user/plan/settlement histories, distinct/hot admission principals, raw-body reserve/grow/release, capacity permits, delivery/top-up backlogs and slow receivers, unknown/known login bursts, registration/invitation/personal-token throttles, and multi-node/failover topology. Fixtures stay loopback/isolated and contain no real credentials or user data.
- Implement scenario execution for the existing 51-cell matrix at final HEAD plus the new surfaces: admission coordination contention; settlement/top-up drain/backlog and leader failover within the M034 bound; `/admin/users`, `/admin/plans`, `/admin/billing`, and `/api/status` query-count/freshness/unknown behavior under load; public site/model/directory/comparison/statistics reads under load; auth throttle/hash saturation and current-thread responsiveness; financial same-account/different-account concurrency, plan expiry, payment replay/CAS, ledger/balance-cache integrity, and reconciliation.
- Add deterministic audits based on observable DB/fixture boundaries: pending requests/reservations/splits converge to zero; no duplicate leader callback or delivery; no double-spend/negative/duplicate posting/lost settlement; CAS/idempotency/backoff/auto-topup invariants hold; no unauthorized admission or lease-cache decision; admin/billing reads issue bounded query counts and never fabricate zero for unavailable data; fail-closed behavior on database/lease loss. Use bounded timeouts, not fixed sleeps, to establish state.
- Record per-scenario latency/throughput/error/refusal/pool-wait/lock-wait/failover/query/freshness facts and explicit unmeasured surfaces in the report. Label measurement/stabilization windows separately from correctness synchronization.

Acceptance evidence: every scenario has a deterministic fixture and pass/fail audit; focused scenario tests run locally as functional checks; no test requires an external provider or real user data; a deliberately failing audit withholds the capacity fact.

### Work package C — Representative Linux and PostgreSQL execution

Intent: execute the 51-cell matrix and all cross-surface scenarios on the final HEAD on required hardware and retain honest evidence.

Required changes:

- After M032–M037 are closed, build the locked release binary at the final commit, record commit/binary SHA-256/size, fixture SHA-256 set, host/OS/kernel/CPU/memory, PostgreSQL version and non-secret configuration class, topology/node count, workload/concurrency/windows, and environment variable names only (never values).
- Run `--run-matrix` for the complete 51-cell matrix and `--capacity-audit` for the cross-surface scenarios against a real PostgreSQL service on representative Linux hardware. Use the shipped release binary and production configuration path; do not substitute functional-only, SQLite-only, or developer-host runs.
- Retain sanitized machine-readable reports under `artifacts/qualification/public-production-m038/` and write an evidence index README that states the exact commands, host/topology, retained report hashes, observed degradation/binding limits, correctness-audit outcomes, and every unmeasured surface. Do not alter historical M009/M020 artifacts.
- If any scenario fails correctness or cannot be measured, record it as failed/blocked/unmeasured truthfully and stop the capacity claim for that surface; do not retry into a passing number or hide a failure.

Acceptance evidence: complete current-HEAD reports exist for a named final commit with representative classification; every matrix cell has a disposition; every audit result and residual degradation is present; reports pass validation/sanitization and contain no secret material.

### Work package D — Operator documentation, gates, and closure record

Intent: publish measured limits without inventing a capacity guarantee and close only on actual evidence.

Required changes:

- Update `docs/deployment.md` and the relevant architecture deep dives with the capacity-audit procedure, report schema/mode, representative-evidence boundary, measured host/topology limits, residual degradation, and unmeasured surfaces. State that no runtime/ceiling/default/cap change is authorized and link the ADR-0039/ADR-0040 gate for any future change.
- Run the full tooling/Rust/format/lint/doc gates listed below and record exact commands/results. Preserve historical evidence, closed milestones, accepted ADRs, and the 51-cell contract.
- Write `plans/closure/public-production/038-status.md` only after all acceptance evidence exists, update the plan Status and roadmap/registry rows, and keep M038 blocked until then.

Acceptance evidence: docs accurately match the reports and do not overclaim; full gates pass; closure record cites exact report paths/hashes/audit outcomes and notes any unmeasured surface or residual limit.

## 8. Failure, cancellation, restart, contention semantics

- Child startup, load-cell timeout, signal, or cleanup failure must terminate/reap children within bounded time, fail the run closed, and omit any claim of completion. A partial report may be written only as an explicitly failed/incomplete artifact if the existing validation rules permit it; it must never contain `qualification_evidence: true` or passing capacity facts.
- Database outage, authentication failure, schema-version mismatch, or lease/fencing loss during a scenario is a failed correctness/environment condition, not a reason to retry into a pass or silently drop a cell. Record the layer/attribution and stop affected measurements. Restart/re-run only after the cause is understood and the complete scenario is re-executed under a new recorded run.
- Node kill, leader kill, slow-provider, client cancellation, and upstream outage scenarios must use observable database/lease/fixture boundaries and bounded convergence windows. Record the actual failover time and verify one fenced leader/one delivery outcome and no stranded reservation, split, or active count. The M034 60 s TTL bound is an expected upper bound to verify, not a substitute for observing the lease/epoch transition.
- Under contention, the runner must distinguish expected admission refusals/429 outcomes from server/database errors and record both. Pool/lock waits and overload `503`/`service_busy` behavior are measured facts, not converted into success. Correctness audits gate all load results.
- Reports capture the workload/topology/measurement window and are not a guarantee for other hardware, PostgreSQL configuration, network, or concurrency. Any sanitization or validation failure aborts the report path; no raw or partial-secret artifact is emitted.

## 9. Compatibility and migration

- No schema, migration, checksum, trigger, manifest, or PostgreSQL baseline change. No configuration leaf or reload-classification change. The new mode/report schema is non-shipping tooling only and is additive; existing `qualification-public-scale.v1` reports, default output paths, and 51-cell matrix fixtures stay unchanged.
- Historical M009/M020 evidence and previous closure records are immutable. New evidence lives under `artifacts/qualification/public-production-m038/`; earlier artifacts are read-only context. `scripts/qualification_sbc.py` and the candidate-comparison tool remain unchanged.
- The runner works against the shipped backend selection (SQLite single for regression, PostgreSQL single/multi for public topology) with no fallback, schema downgrade, dual write, or qualification-only persistence contract. Existing environment variable names (`EGGPOOL_QUALIFICATION_DATABASE_URL` for qualification, `EGGPOOL_TEST_POSTGRES_URL` for Rust PostgreSQL tests) are the only credential/URL inputs and their values are never printed or stored.
- No new ADR is needed because no runtime, ceiling, persistence, coordination, or policy decision changes. If measurement indicates a production change is needed, this plan stops and a separate ADR/plan owns it.

## 10. Required tests

- Focused tooling tests in `tests/tooling/test_qualification_public_scale.py`: existing 51-cell matrix contract remains green; new `--capacity-audit` mutual exclusion and default output; new report schema required/optional fields and bounds; representative vs functional classification cannot be spoofed; secret-shaped and oversized/nested input is rejected; unmeasured surfaces stay absent/null rather than zero; correctness-audit failure withholds capacity facts; child-reap/cleanup failure fails closed; historical mode outputs and `--functional-only` labels unchanged.
- `tests/tooling/test_qualification_public_candidate_comparison.py`: unchanged behavior, no fixture/CLI coupling to the new mode.
- Scenario-level functional tests on local SQLite/disposable PostgreSQL (guarded by the existing PostgreSQL URL-gating convention) exercise report shape and audit outcomes for the new cross-surface scenarios without requiring representative hardware; these are labelled functional checks and never set `qualification_evidence: true`.
- Representative execution itself is the acceptance test for the complete matrix and cross-surface scenarios: every cell/scenario has an observed disposition, all correctness audits pass or failures are recorded, and no fixed sleep is used to establish state. Re-run affected cells/scenarios after any infrastructure retry and preserve the final complete evidence set.
- Full verification gates listed below, including strict Clippy default/no-default, no-default check, serial Rust tests, Ruff, Pyright, tooling pytest, release-doc validation, and `git diff --check`.

## 11. Required verification commands

Baseline/focused gates:

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Representative-host execution (after M032–M037 are closed; the operator exports the PostgreSQL URL through the environment; never echo or embed its value):

```bash
cargo build --manifest-path rust/Cargo.toml --locked --release
ulimit -n 65535
python3 scripts/qualification_public_scale.py --run-matrix \
  --binary rust/target/release/eggpool \
  --output artifacts/qualification/public-production-m038/matrix-linux.json
python3 scripts/qualification_public_scale.py --capacity-audit \
  --binary rust/target/release/eggpool \
  --output artifacts/qualification/public-production-m038/capacity-audit-linux.json
```

Use the repository tool's actual interpreter/mode naming if the extension lands slightly differently, but preserve the exact 51-cell matrix contract and record the exact commands actually run. Do not claim a command was run unless its result is recorded.

## 12. Documentation updates

- `docs/deployment.md` — add the current-HEAD capacity-audit procedure, mode/report schema, representative-hardware and real-PostgreSQL prerequisites, measured limits/degradation/unmeasured surfaces, and the no-ceiling/no-default-change boundary.
- `architecture/deep-dive-deployment.md`, `architecture/deep-dive-database.md`, and `architecture/deep-dive-background.md` — record how the audit exercises the shipped deployment, coordination/persistence, and background-task paths and where residual limits sit.
- `architecture/deep-dive-billing.md`, `architecture/deep-dive-dashboard.md`, `architecture/deep-dive-security.md`, and `architecture/deep-dive-on-prem-user-access.md` — only as needed so each measured public surface’s limits/freshness/auth facts match the retained report; no new policy or promise.
- `plans/closure/public-production/038-status.md` — write only after representative execution and full gates; cite exact reports, host/topology, commands, audits, and unmeasured surfaces. Update `plans/subsystems/public-production-roadmap.md` and `plans/registry.md` rows/status at closure, preserving M001–M031 history and M032–M037 closure records.
- Preserve accepted ADRs, historical M009/M020 evidence, earlier closure records, and `scripts/qualification_sbc.py`; do not rewrite them to fit new evidence.

## 13. Acceptance criteria

- `public-production` M032–M037 are implemented and closed through their closure records at the final baseline, with no unresolved correctness or schema/contract failure. `public-production` M038 remains blocked before that closure.
- Representative Linux hardware and a real PostgreSQL service execute the complete existing 51-cell matrix and every scoped cross-surface capacity-audit scenario against the exact final release binary and commit, with the shipped production configuration path and no SQLite fallback or qualification-only server path.
- Retained sanitized reports identify commit, binary SHA-256/size, fixture SHA-256s, host/OS/kernel/CPU/memory, PostgreSQL version/non-secret configuration class, topology/node count, workload/concurrency/window, observed latency/throughput/errors/refusals/pool and lock waits/failover/query/freshness facts, correctness-audit outcomes, and explicit unmeasured surfaces. Reports contain no DSN/credential/token/cookie/password/prompt/body/raw-address/account identifier/provider payload and fail closed on sanitization/validation failure.
- Every load scenario’s correctness audit passes before its capacity fact is reported: admission fairness/raw-body/permit exactness and fail-closed node-lease behavior; delivery/top-up idempotency, CAS/backoff, no network in transaction, no duplicate leader, and failover bounded by the M034 60 s TTL; bounded/complete/stale/unknown operator and billing reads with no fabricated zero; public site figures/CSP/script-free behavior; auth throttle/Argon2 containment/enumeration resistance/current-thread responsiveness; and same/different-account financial atomicity, no double-spend, no duplicate/lost posting or settlement, plan-expiry/auto-topup/payment-replay/ledger/balance-cache/reconciliation integrity.
- `--capacity-audit` is additive and tests prove the existing 51-cell `--run-matrix` contract, `--functional-only`, `--m008-reproduction`, default output paths, report schema, historical evidence, and `scripts/qualification_sbc.py` are unchanged. Functional-only/developer-host runs are labelled `functional_only` / `qualification_evidence: false`.
- Full default/no-default checks, strict Clippy, serial workspace tests, Ruff, Pyright, tooling pytest, release-doc validation, and `git diff --check` pass. Documentation states measured binding limits and no broader capacity guarantee.
- No production code/schema/migration/config/runtime/transport-ceiling/provider/cap/queue/refusal/route/protocol/public-figure/settlement-policy change lands in M038; any proposed change is stopped and routed to a separate accepted decision.

## 14. Stop conditions

Stop and report rather than improvise when:

- any hard dependency `public-production` M032–M037 is not implemented/closed, or its closure evidence leaves a relevant correctness gap;
- representative Linux hardware or a real PostgreSQL service is unavailable, or the available host is developer/virtualized/functional-only;
- a correctness audit fails, a child/database/lease is lost, or evidence attributes a failure to a production defect — do not paper over it with a retry, threshold change, or in-milestone production edit;
- sanitization or report validation cannot be proven, or an artifact would contain a secret, credential, raw address/body/prompt, provider account identifier, or unbounded data;
- measurement suggests a runtime, transport-ceiling, provider-fan-in, admission/default, cap/queue/refusal, schema, or policy change; route it to a separate accepted ADR/plan under the ADR-0039/ADR-0040 gate;
- preserving existing 51-cell/historical evidence conflicts with a proposed runner change, or the work expands into production behavior, a new service, a new external dependency, or another subsystem.

## 15. Closure evidence required

- Implementation closure records for M032–M037 with focused/full gates and no unresolved acceptance item.
- Final commit SHA and branch, locked release binary SHA-256/size, fixture SHA-256 set, host/OS/kernel/CPU/memory facts, PostgreSQL version and non-secret configuration class, topology/node count, and exact commands env-name-only credentials note.
- Path and hash of the complete current-HEAD `--run-matrix` report and `--capacity-audit` report under `artifacts/qualification/public-production-m038/`, plus the evidence index README; every matrix cell disposition and every cross-surface scenario result and correctness-audit outcome.
- Statement of measured binding limits, residual degradation/error/refusal facts, failover duration, query/freshness facts, and every unmeasured surface; no capacity guarantee beyond the recorded hardware/topology/workload.
- Tooling test evidence for new mode/schema/sanitizer/classification/correctness-gate and unchanged existing-mode/51-cell contract; full Ruff/Pyright/pytest, Rust fmt/check/clippy/test default and no-default, release-doc validation, and `git diff --check` results.
- Confirmation that no production code/schema/migration/config/runtime/ceiling/provider/cap/queue/refusal/route/protocol/public-figure/settlement-policy change landed in M038; historical M009/M020 evidence, M001–M031 closure records, accepted ADRs, and `scripts/qualification_sbc.py` remain unchanged.
- Written `plans/closure/public-production/038-status.md` and updated plan/roadmap/registry status only after all evidence above exists.

## 16. Handoff notes

- This plan is `blocked`; do not start representative claims, edit historical evidence, or mark it ready until M032–M037 close and the operator supplies representative Linux hardware plus a real PostgreSQL service.
- Re-check the repository head, schema head, and M032–M037 closure state before implementation; do not hardcode a stale schema/version or binary identity. If upstream heads moved, record the actual final baseline and use the additive non-shipping schema for the report.
- Treat every environment credential/URL as sensitive: refer only to `EGGPOOL_QUALIFICATION_DATABASE_URL` and `EGGPOOL_TEST_POSTGRES_URL`; never put values in commands, logs, reports, fixtures, or the plan. Use controlled local/loopback upstream fixtures, not real provider keys.
- Rust tests run serially with `--test-threads=1`. Keep matrix/capacity-audit executions resource-supervised and bounded; do not run them in parallel on the same host or treat a developer-host functional smoke as evidence.
- Preserve the existing 51-cell contract and historical baselines when extending the runner. If a scenario cannot be measured safely or deterministically, report it as unmeasured/blocked instead of weakening the audit or inventing a figure.
