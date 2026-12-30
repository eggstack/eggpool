# Public Production Milestone 9 — Public-scale serving-envelope qualification on PostgreSQL and multi-instance

Status: implemented

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-9--public-scale-serving-envelope-qualification-on-postgresql-and-multi-instance`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4 (storage topology; PostgreSQL only when explicitly configured), 13 (operator-public exposure and fail-closed gates), and 14 (settlement evidence).
- `plans/000-long-term-specification.md#5-performance-posture` — capacity and latency claims remain evidence-gated; no unmeasured guarantee.
- `plans/000-long-term-specification.md#6-non-goals` — no hosted multi-tenant control plane, no second routing/coordinator stack, no automatic runtime change.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — implemented by `public-production` M006.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — implemented by `public-production` M007.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` — capacity facts and the evidence gate.
- Accepted: `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime or ceiling change on the measured evidence; fresh evidence and a separate accepted decision are required for any change.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement evidence remains authoritative.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite local topology unchanged.

Primary class: infrastructure

## 1. Objective

Measure and record the public-scale serving envelope of a declared-public instance on representative Linux hardware with a real PostgreSQL service, on single-node PostgreSQL and multi-process/multi-node PostgreSQL deployments. Cover per-node and fleet throughput, latency, error behavior, database contention and pool wait, shared-limit and lease overhead, failover behavior, and settlement correctness at 64, 256, and 1,024 client concurrency per node and at aggregate load across nodes, with finite and paced-stream workloads and explicit failure scenarios.

This milestone owns only the representative-hardware serving-envelope qualification. Local functional-only SQLite and PostgreSQL startup/health qualification was split into `public-production` M019, which is implemented and closed through `plans/closure/public-production/019-status.md`; its reports are `functional_only` and are not capacity or serving-envelope evidence. This milestone changes no production runtime flavour, transport ceilings, provider fan-in, admission ceilings, configuration defaults, or protocol behavior. Any proposed ceiling change must stop here and go through a separate accepted decision under `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`.

## 2. Preflight dependency and former block

Hard dependency: `public-production` M008's Linux paced-stream convergence condition. `public-production` M008's original closure record stays `conditionally closed` through `plans/closure/public-production/008-status.md` and immutable; `public-production` M020 observes the 1,024/1,025 reproduction on representative Linux hardware and closes the roadmap's M008 row through M020. A run whose correctness assertions tolerate stranded pending reservations cannot distinguish a capacity result from a known convergence defect, so that condition had to be observed before envelope closure.

`public-production` M006, M007, M018, and the functional-only split `public-production` M019 are closed, and ADR-0042/ADR-0043 are accepted, so the harness and multi-instance/backend prerequisites are in place. The operational prerequisites — representative Linux hardware and a real PostgreSQL service — were supplied by the operator; a virtualized or developer host remains functional-only and cannot support a public serving-envelope claim. `public-deployment` M008 package D remains a separate physical-SBC record, and `scripts/qualification_sbc.py` is the sole physical-SBC runner, not a server/PostgreSQL runner. The first representative-host matrix exposed the `public-production` M023 shared-coordination snapshot-before-lock defect; M023 owns that production corrective, and the final M009 evidence is the rerun on the corrected binary.

## 3. Current implementation evidence

- `scripts/qualification_public_scale.py` and the fixtures under `tests/tooling/fixtures/qualification/public-scale-*.toml` define the non-shipping 51-cell matrix across SQLite single, PostgreSQL single, and PostgreSQL multi, with finite and paced-stream workloads at 64, 256, and 1,024 client concurrency per node, load shapes, and explicit failure scenarios. The matrix executed all 51 cells on the representative Linux host (Linux `6.8.0-149-generic`, x86_64, 16 logical CPUs, Intel Core i9-9900K, no virtualization) against PostgreSQL 16.16 using the final release binary `5ca697214a45d005d0d08c905f1a5cabfb8bb3a043042adcc7fd21e033f7b35e` (size `77986392`); the evidence index records every cell, raw error/degradation fact, and binding limit.
- Early retained `public-production` M009 reports stay unchanged: `matrix.json` shows the original 51 blocked cells, and the SQLite single health smoke and PostgreSQL parser-only functional reports carry `evidence_class: functional_only` with no capacity or serving-envelope claim. The pre-M023 representative matrix report `matrix-linux-2026-12-24.json` is retained as the defect trigger evidence for `public-production` M023, and the final rerun on the corrected binary is recorded separately with raw PostgreSQL degradation facts rather than a capacity guarantee.
- `public-production` M019 is closed and owns the local functional-only split: `scripts/qualification_public_scale.py --functional-only` renders every node config with unique loopback ports and runs the shipped config parser; with `EGGPOOL_QUALIFICATION_DATABASE_URL` supplying a disposable local PostgreSQL database it starts single-node or two-node PostgreSQL and observes the HTTP health boundary; without it PostgreSQL stops after parser validation. Its retained reports under `artifacts/qualification/public-production-m019/` are labelled `evidence_class: functional_only`, `qualification_evidence: false`, and leave all 51 matrix cells `not_run` with `functional_only_is_not_qualification`. Neither those reports nor the functional smoke close M008 or satisfy this milestone's envelope gate.
- `scripts/qualification_sbc.py` is the sole physical-SBC runner: loopback-only, aggregate-only, non-CI, refusing unless Linux/aarch64 and a device-tree board model are visible. It records bounded scalar evidence and the paced-stream fixture's own observed peak open streams, not a server-side connection count, and records the stabilization window used. `scripts/qualification_public_candidate_comparison.py` drives it twice, refuses any fixture that does not declare `[deployment].capacity = "public"`, reports paired observed facts without a verdict, and sanitizes bounded scalar evidence.
- Retained evidence under `artifacts/qualification/deployment-capacity-m009/` and `plans/closure/deployment-capacity/009-status.md` records the prior comparison on a virtualized Linux guest: ADR-0040 records the measured positions (shipped 1,024/1,024 transport ceilings, provider fan-in 32, paced-stream fixture peak at or below 34, no transport refusal at measured load, and 2,161 request rows with 7–35 left pending with an active reservation at client concurrency 1,024/1,025). No public serving envelope is published from that host.
- `plans/closure/public-deployment/008-status.md` records package D blocked because its runner is Linux-only and the development host is macOS; packages A, B, C, and E are implemented.
- `public-production` M006's plan defines the PostgreSQL backend, paired schema/migration authority, backend-neutral errors, and SQLite-only capability refusal. `public-production` M007's plan defines `[cluster].mode`, shared coordination ports, shared limits/caps, capacity permits, node/leader leases with fencing, singleton task leadership, and cluster refusal of node-local personal-upstream mutation. `public-production` M008's plan defines the convergence repair and deterministic regression tests. `public-production` M018's closure record defines the production shared lease-backed capacity permits, database-time expiry, node-lease epoch fencing, bounded serialization replay, and single-mode/SQLite process-owned distinction.
- `rust/src/main.rs` still creates one Tokio `current_thread` runtime; `rust/src/server/mod.rs` still sets `max_connections(1024)` and `max_in_flight_requests(1024)`. No runtime or ceiling change is authorized by this milestone.
- `docs/deployment.md` documents the closed public-scale qualification boundary, the representative-host final matrix with its measured degradation and binding limits, and links the retained evidence indexes; no PostgreSQL serving-envelope capacity guarantee is claimed beyond measured evidence.

## 4. Invariants that must not regress

- No shipped runtime flavour, transport ceiling, provider fan-in, admission default, rate default, or request-path behavior changes in this milestone. Any evidence that a change is justified goes to a separate ADR, not into this plan.
- One routing, eligibility, coordinator, wire, and billing core serves every topology. The qualification runner drives the shipped release binary and production configuration; it does not add a qualification-only server path or fork behavior.
- SQLite remains the local default with one connection, one serialized gate, and one worker on WAL/NORMAL. PostgreSQL is explicit only, requires its configured backend, and never silently falls back to SQLite. Multi mode requires PostgreSQL and an operator-public deployment profile and fails startup otherwise.
- Strict monetary and authorization correctness is part of every measurement: budgets, prepaid balances, plan allowances, ledger postings, settlements, credits, sessions, policies, and grants must not double-spend, lose a settlement, duplicate a posting, or gain an unauthorized admission. No lease, cache, or measurement mode decides a monetary or authorization outcome.
- Every admitted request reaches a terminal state, and no pending request with an active reservation remains after the bounded convergence window established by `public-production` M008. A failed finalization remains recoverable; a node crash or database outage does not strand a hold or erase settlement evidence.
- Deployment-wide safety limits are enforced deployment-wide in multi mode, or explicitly labelled per node. A limit that is still process-local must be recorded as node-local and must not be presented as a fleet limit. Capacity permits use node/leader leases and fencing; expired permits are released and a lapsed node stops new admissions.
- Background tasks that are deployment-wide have one fenced leader. Node-local buffer flushes may run per node but do not duplicate event identity. SQLite checkpoint and automatic backup do not run under PostgreSQL.
- Node-local configuration and personal-upstream file mutation is refused in multi mode before any write. Config/secret parity across nodes is operator-owned and is recorded in the deployment evidence, not assumed.
- Qualification artifacts are sanitized and bounded. No secret, credential, token, DSN, prompt, request or response body, raw endpoint, raw address, upstream account identifier, or provider payload is stored. Configuration values are represented by safe key names or classes, never values.
- Every envelope report is reproducible from the recorded commit, binary SHA-256, fixture SHA-256, host hardware/OS/kernel, PostgreSQL version and relevant non-secret configuration, topology (single host multi-process or multi-host), node count, concurrency, workload profile, and stabilization window.
- Correctness tests and harness synchronization use observable fixture boundaries or database state with bounded timeouts. Fixed millisecond sleeps and yield-count loops do not establish correctness. A runner timing window is labelled and recorded as a measurement window, never used to guess a state transition.
- No capacity claim is broader than the measured hardware, PostgreSQL configuration, network, topology, and workload. A virtualized or developer host, loopback SQLite run, or `functional_only` startup/health smoke (including `public-production` M019) is never a serving-envelope qualification.
- `public-production` M008's original closure record stays conditionally closed while its roadmap row closes through `public-production` M020; `public-production` M019's functional-only boundary remains recorded; historical closure records and early retained M009 reports remain immutable. The final representative matrix report is a new retained file on the corrected binary, and no production change lands in M009 itself (the matrix-exposed defect is corrected by `public-production` M023).

## 5. Scope

### In scope

- Execute the existing 51-cell matrix on representative Linux hardware with a real PostgreSQL service: SQLite regression, single-node PostgreSQL, and multi-node PostgreSQL (at least two nodes sharing one database, three if available) at 64, 256, and 1,024 client concurrency per node and aggregate load across nodes, with finite and paced-stream workloads and explicit failure scenarios.
- Measure per-node and fleet throughput, latency, time-to-first-token where available, error/refusal counts, database contention and pool/lock wait, shared-limit and lease overhead, failover and reconciliation behavior, and correctness audits for settlement, ledger, balance, budgets, credits, permits, leaders, shared limits, pending requests/reservations, outage fail-closed behavior, lease expiry/fencing, and node failure.
- Produce machine-readable reports, a sanitized evidence index, binding-limit and layer analysis, operator procedure notes, and a closure record only after the representative-hardware runs execute.
- Run the full verification gates and report exact commands/results truthfully.

### Explicitly out of scope

- Local functional-only SQLite/PostgreSQL startup/health qualification; that is owned by the closed `public-production` M019 and its `functional_only` reports are not capacity evidence.
- Closing `public-production` M008's Linux paced-stream reproduction condition or rewriting its conditional closure.
- Production runtime/schema/migration/checksum/configuration leaf/protocol/route/status/header/dependency/ceiling changes; any such proposal stops here and goes to a separate ADR under ADR-0039/ADR-0040.
- A second qualification runner, a qualification-only server path, a new coordination service, cross-node stream forwarding, or a SQLite fallback.
- Hosted CI claims, virtualized/developer-host capacity claims, or fleet extrapolation beyond measured evidence.

## 6. Required production changes

No production code, schema, migration, configuration leaf, protocol, route, header, dependency, or ceiling change. The runner, fixtures, matrix, sanitizer, child supervisor, and local functional startup path already exist; only non-shipping qualification-tooling repairs or extensions strictly needed to execute and report the representative-hardware matrix may land in `scripts/qualification_public_scale.py` and `tests/tooling/`, keeping `scripts/qualification_sbc.py` as the sole physical-SBC runner. Any runtime/ceiling/default change is out of scope and requires a separate accepted ADR.

## 7. Ordered work packages

### Work package A — Preflight: dependency closure, representative host, and PostgreSQL service

Intent: prove the hard dependency and qualification environment are real before any load cell runs.

Required changes:

- Confirm `public-production` M008's Linux paced-stream 1,024/1,025 reproduction/attribution condition is observed through `public-production` M020 (its original closure record stays conditionally closed and immutable); if a rerun lacks that condition, stop and record the affected cells as blocked.
- Record the representative Linux host (hardware, OS, kernel, CPU/memory/network), PostgreSQL service version and non-secret configuration, topology and node identities, config/secret parity, and the committed repository baseline with binary and fixture SHA-256 hashes.
- Verify fixtures declare `[deployment].capacity = "public"`, multi mode uses PostgreSQL with an operator-public profile, and no path falls back to SQLite.

Acceptance evidence: a preflight record naming the host, service, baseline, binary/fixture hashes, topology, and non-secret configuration; if any prerequisite is absent, the milestone remains blocked with no envelope claim.

### Work package B — SQLite regression and single-node PostgreSQL baseline

Intent: establish correctness and performance baselines on the shipped local store and a single-node PostgreSQL instance on representative hardware.

Required changes:

- Run SQLite regression at the same public posture as available, and single-node PostgreSQL at 64, 256, and 1,024 per-node client concurrency for finite and paced-stream workloads; record host class and PostgreSQL configuration.
- Measure per-node latency, time-to-first-token where available, throughput, error/refusal counts, database pool/lock wait, shared-limit overhead, and request/reservation state. Verify schema/migration parity and that SQLite-only checkpoint/backup paths are refused under PostgreSQL.
- Audit settlement/ledger/balance consistency, pending-request convergence, and capacity permits after each cell. Do not accept a cell whose correctness audit fails even if performance is higher.

Acceptance evidence: reports for every matrix cell with exact host, PostgreSQL version/configuration, topology, workload, stabilization window, and disposition; correctness audits pass or name the failure; the evidence index records every cell that could not be run.

### Work package C — Multi-instance serving-envelope runs

Intent: measure fleet behavior and prove shared coordination and task leadership under representative-hardware load and failure.

Required changes:

- Run at least two PostgreSQL nodes sharing one database (three if available for leader failover sampling), recording node identities, config/secret parity, and database connection limits. Use the real operator-public config, shared coordination ports, and `public-production` M018 shared lease-backed capacity permits.
- Verify fleet-wide admission fairness/token/request/member/raw-body/per-principal and registration/invitation/login throttles, capacity permits and member-tier concurrency, health/quota visibility, cross-node sessions and admin/CSRF flows, and refusal of node-local personal-upstream mutation. Record actual partition/lease semantics rather than claiming exact bounds where overlap is documented.
- Exercise process stop/kill of a node, leader failover, lease expiry/fencing, PostgreSQL outage/restart, pool saturation, and client cancellation/backpressure. Verify no new admissions from a lapsed node, one leader per deployment-wide task, no duplicate event identity for node-local flush, and recovery/reconciliation after the outage.
- Audit ledger/balance/settlement/posting/permit/pending-reservation correctness across nodes. Assert no double post, lost settlement, duplicate credit, unauthorized admission, or cross-node stream forwarding.

Acceptance evidence: reports showing per-node and fleet metrics with all correctness audits; failure scenarios record observed lease/failover/recovery behavior; any unmeasured or failed cell is truthful; no runtime or ceiling change is made.

### Work package D — Binding-limit and layer analysis

Intent: explain what limits the measured system rather than reporting only aggregate numbers.

Required changes:

- Analyze PostgreSQL connection/pool wait, lock wait, transaction/statement latency, CPU/memory/network saturation, provider fixture limits, node connection ceilings, shared-limit/lease overhead, and any admission refusals. Identify whether the binding limit is database, application CPU, network, provider fan-in, client load generator, or coordination overhead.
- Record where throughput, latency, error rate, failover time, or reconciliation time degrades and where the measurement does not support extrapolation. Distinguish per-node physical limits from deployment-wide shared limits. Do not project fleet capacity linearly without measured evidence.
- Produce a failure/layer narrative alongside the machine-readable reports, using only sanitized facts and bounded classifications.

Acceptance evidence: the evidence index names the measured binding limits and unmeasured cells for each topology/configuration; the narrative makes no universal guarantee and does not claim a ceiling change.

### Work package E — Documentation, verification, and closure

Intent: make the representative-hardware qualification reproducible for an operator and close the milestone against executed evidence.

Required changes:

- Update `docs/deployment.md` with the envelope qualification procedure, topology/configuration interpretation, measured limits, and operator-owned PostgreSQL/load-balancer/TLS/backup responsibilities; update architecture deep dives only where the shipped qualification boundary is described.
- Run the full default/no-default check, strict Clippy, serial workspace suite, tooling suite, release-doc validation, and `cargo build --locked --release`. Record exact commands and results in the closure record and evidence index; do not claim a command that was not run.
- If any measured result justifies a runtime/ceiling/default change, stop and propose a separate ADR under ADR-0039/ADR-0040; otherwise leave production behavior unchanged.

Acceptance evidence: all reports and the evidence index are reproducible and sanitized; correctness audits pass; full gates pass or are truthfully reported; closure record, roadmap, and registry are updated; no unsupported serving-envelope claim is published.

## 8. Failure, cancellation, restart, contention semantics

- **Preflight refusal.** The M008 paced-stream condition is observed through `public-production` M020 for this execution; if a rerun lacks that condition, or the host is not representative Linux hardware, or the PostgreSQL service is unavailable or misconfigured, the affected cells are `blocked` or `not run`; a virtualized/developer-host run or a `functional_only` startup smoke (including `public-production` M019) is never accepted as closure evidence for this milestone.
- **Pending-request convergence failure.** If any cell shows a request still pending with an active reservation beyond the bounded convergence window, fail the cell and stop the matrix rather than publishing a capacity result; attribute the failure to the convergence owner.
- **Node stop/kill.** The node's admitted streams fail at the client as defined by the shipping behavior; its leases expire and are fenced; new admissions from the lapsed node stop; permits expire; surviving nodes continue while PostgreSQL is available. Pending requests are reconciled within the `public-production` M008 bound and settle exactly once.
- **Leader failure/failover.** A stopped leader's lease expires and a surviving node takes the deployment-wide task with a higher fencing epoch. Two leaders must not write as leader simultaneously; duplicate task attempts are fenced or idempotent. A node that cannot reach the database or renewal channel fails closed for leadership and admission.
- **PostgreSQL outage/restart.** During the outage, strict budget/ledger/admission decisions fail closed rather than using a cache or SQLite fallback. No transaction is held across a provider stream or a long client wait. After restart, reconciliation and finalization drain within their bounded window, with no duplicate posting, lost settlement, negative balance, or stranded reservation.
- **Contention/pool saturation.** Pool wait, lock wait, and admission refusals are recorded with bounded categories; the runner does not retry forever or hide failures. Database errors never become a successful charge or an invented authorization. No capacity claim is made from a saturated or failed cell.
- **Client disconnect/cancellation/backpressure.** The shipping stream/execution owner observes cancellation, stops upstream work, records the terminal outcome, and settles only incurred usage. The qualification runner records the result and audits that no reservation or pending row remains after the convergence bound.
- **Runner interruption/timeout.** The runner terminates and reaps every child node it started, records any incomplete cell as `not run` or `blocked` with the reason category, and does not publish a partial report as a pass. A rerun starts from a clean database or fixture snapshot and records that fact.
- **Sanitization failure.** If an artifact would contain a secret, credential, DSN, prompt, body, raw endpoint, or raw address, the run stops and the artifact is not written; the failure is corrected in the sanitizer before publication.
- **Correctness audit mismatch.** A settlement, ledger, balance, permit, leader, or pending-reservation mismatch fails the cell and may stop the matrix. It is never averaged away or reported as a performance-only result.

## 9. Compatibility and migration

- No production schema migration, configuration leaf, protocol change, HTTP status change, or runtime default. Envelope runs use the backend and cluster configuration that `public-production` M006, M007, and M018 ship; no new leaf is invented here.
- SQLite local behavior and schema remain unchanged. PostgreSQL and multi-instance runs use the explicit backend/cluster configuration; there is no automatic SQLite-to-PostgreSQL migration and no dual-write path.
- Qualification tooling is non-shipping, non-CI, and operator-run. It does not become a runtime dependency; the shipped binary contains no Python runtime fallback. Artifacts live under `artifacts/qualification/` and are sanitized. The `public-production` M019 functional-only startup path does not change the envelope matrix or report schema version.
- Rollback removes any new envelope tooling/artifacts and leaves production untouched. No production database downgrade is performed or claimed. The operator owns PostgreSQL backup, restore, HA, and upgrade.
- Existing qualification evidence, M019 reports, and closure records remain immutable. Any later qualification claim is recorded as a new report, not by rewriting history. The split of M009's local functional work into M019 changed only planning/ownership scope and retained both milestones' historical reports unchanged.

## 10. Required tests

- Representative-hardware execution of the 51-cell matrix on representative Linux hardware with a real PostgreSQL service at 64, 256, and 1,024 per-node concurrency for finite and paced-stream workloads on SQLite regression, single-node PostgreSQL, and multi-node PostgreSQL; include the failure scenarios named in scope and record any cell that cannot be run. `public-production` M019 `functional_only` tests/reports are not a substitute.
- Correctness audits using observable fixture/database state: balanced ledger/postings, no duplicate credit, no lost settlement, no stranded pending reservation after the `public-production` M008 bound, one deployment-wide leader, bounded capacity permits, shared limits not multiplied, database outage fail-closed, and node lease-loss fencing. Synchronize on barriers/state with bounded timeouts; no fixed sleeps for correctness.
- Tooling tests for matrix generation, fixture parsing, declared-public posture requirement, topology/config validation, report schema, cell disposition vocabulary, refusal of a multi-mode SQLite or local/inherit combination, sanitization with seeded secrets/DSNs/prompts/raw addresses, and child cleanup. Functional smoke tests may run on a non-representative host only when labelled `functional_only` and must never be accepted as qualification evidence.
- Existing Rust suites remain green, including `public-production` M006 backend/contract/schema tests, M007 multi-instance tests, M008 convergence regression tests, and M018 shared capacity permit tests; run full default/no-default checks, strict Clippy, and the serial workspace suite.
- Tooling guards: `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`, release-doc validation, and any planning/milestone/closure-citation guards.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
~~~

Also run the qualification runner's own `--help` and the exact matrix invocation recorded by work package A on representative Linux hardware with a real PostgreSQL service; the exact invocation, host, PostgreSQL service, commit, and binary/fixture hashes must be recorded verbatim in the evidence index and closure record. Run `cargo build --manifest-path rust/Cargo.toml --locked --release` for the measured binary when dependencies/features are unchanged. Do not hand-edit a report or claim a command that was not actually run. `--functional-only` without a representative-hardware matrix is not this milestone's verification.

## 12. Documentation updates

- `docs/deployment.md` — envelope qualification procedure, topology/configuration matrix, measured limits/binding constraints, interpretation, operator-owned PostgreSQL/load-balancer/TLS/backup responsibilities, and the functional-only split boundary.
- `architecture/deep-dive-deployment.md` and `architecture/deep-dive-database.md` (and `architecture/deep-dive-background.md` if task leadership/lease behavior is described) — state that qualification is non-shipping and evidence-gated, without claiming a new capacity envelope or changing the shipped ceilings.
- `plans/closure/public-production/009-status.md` on closure; update `plans/subsystems/public-production-roadmap.md` §12 and status header, and `plans/registry.md`, in the same closure commit.
- `artifacts/qualification/public-production-m009/README.md` — envelope evidence index with exact commands, host, PostgreSQL version/configuration, fixtures, commit, binary hash, matrix cells, dispositions, and binding-limit notes; keep the existing split note.

## 13. Acceptance criteria

- `public-production` M008's Linux paced-stream 1,024/1,025 reproduction/attribution condition is observed through `public-production` M020 (the original closure record stays conditionally closed and immutable) before envelope closure.
- Any production defect exposed during matrix execution is registered as a separate corrective outside M009; the `public-production` M023 shared-coordination lock-ordering corrective owns the defect the first matrix exposed, and M009's final evidence uses the corrected release binary with no production change inside M009.
- Runs on representative Linux hardware with a real PostgreSQL service cover SQLite regression, single-node PostgreSQL, and multi-node PostgreSQL at 64, 256, and 1,024 client concurrency per node and aggregate load across nodes, with finite and open-stream workloads, shared limits/caps enabled, auth/budget/plan/ledger/settlement active, and failure/lease scenarios as available.
- Every run records its exact commit, binary/fixture hashes, host hardware/OS/kernel, PostgreSQL version and non-secret configuration, topology, node count, workload, and stabilization window; a virtualized/developer host or `functional_only` report produces no serving-envelope claim and cannot satisfy this criterion.
- Correctness audits show no double-spend, no lost settlement, no duplicate posting/credit, no unauthorized admission, one deployment-wide task leader, bounded capacity permits with documented partition overlap, shared limits enforced deployment-wide, PostgreSQL outage fail-closed, and node failure lease expiry/fencing with reconciliation within the `public-production` M008 bound.
- Evidence records where throughput, latency, error rate, failover, or reconciliation degrades and names the binding limits and unmeasured cells; no guarantee exceeds measured evidence.
- All artifacts are sanitized and bounded, with no secret, credential, DSN, prompt, body, raw endpoint, raw address, upstream account, or provider payload; no published capacity claim is unsupported by the reports.
- Full default/no-default check, strict Clippy, serial workspace suite, tooling suite, release-doc validation, and reproduction commands pass; closure record, roadmap, and registry are consistent, with no runtime/ceiling change unless separately accepted under ADR-0039/ADR-0040.

## 14. Stop conditions

Stop and report rather than improvise when:

- The `public-production` M008 paced-stream condition is not observed through `public-production` M020, or `public-production` M006, M007, or M018 is incomplete; do not qualify a missing fixed-convergence system.
- representative Linux hardware or a real PostgreSQL service is unavailable; do not present a virtualized host, loopback SQLite run, or `public-production` M019 `functional_only` smoke as public-scale qualification.
- a run requires a runtime flavour, transport ceiling, provider fan-in, admission default, rate default, or request-path change; write a separate ADR with a paired comparison under ADR-0039/ADR-0040 instead.
- the solution would add a second routing/coordinator core, a qualification-only server path, a new coordination service, cross-node stream forwarding, or a SQLite fallback; do not build it into qualification tooling.
- the matrix needs a schema migration or configuration leaf beyond `public-production` M006/M007/M018; stop and register the owning corrective/implementation work.
- an artifact would contain a secret, credential, DSN, prompt, body, raw endpoint, or raw address; fix the sanitizer or stop publication.
- a correctness audit fails, a lease permits two leaders, a settlement double-posts or is lost, a reservation remains stranded beyond the bound, or a cell cannot be attributed; do not publish it as a capacity result.
- a capacity/latency/availability guarantee would be broader than the measured hardware/config/topology; do not publish it.

## 15. Closure evidence required

- Complete representative-hardware matrix reports and evidence index for SQLite regression, single-node PostgreSQL, and multi-node PostgreSQL at the named concurrencies/workloads, with exact commit/binary/fixture hashes, host hardware/OS/kernel, PostgreSQL version/configuration, topology, and per-cell dispositions.
- Correctness audit results for settlement, ledger, balance, budgets, credits, permits, leaders, shared limits, pending requests/reservations, outage fail-closed, lease expiry/fencing, and node failure, including any failed/blocked/not-run cell.
- Binding-limit and layer analysis with per-node and fleet metrics, database contention/pool wait, shared-limit/lease overhead, failure/recovery observations, and a statement of what the measurements do not support.
- Exact commands run and their results, truthfully labelled local/CI/host; full default/no-default checks, strict Clippy, serial workspace suite, tooling suite, and release-doc validation.
- Sanitization review evidence and confirmation no secret/raw data entered artifacts; operator deployment-guide updates; closure record, roadmap/registry updates; confirmation that no runtime/ceiling/default change was made without a separate accepted ADR. `public-production` M019's `functional_only` reports are retained as context only and are not closure evidence for this milestone.

## 16. Handoff notes

- This milestone now owns only the representative-hardware serving-envelope qualification. The locally closable functional-only split is `public-production` M019, already implemented and closed; do not duplicate it, expand its scope, or present its `functional_only` smoke as capacity evidence.
- Start from the recorded 51-cell matrix and reuse the existing sanitizer/evidence discipline; do not invent a new evidence format or a second qualification runner that bypasses the physical-SBC refusal. Keep `scripts/qualification_sbc.py` as the sole physical-SBC runner.
- The prerequisites were satisfied in execution through `public-production` M020 (observed M008 paced-stream condition), representative Linux hardware, and real PostgreSQL 16.16; reruns still require those conditions and must record exact commands/results.
- Supply PostgreSQL connection details and credentials only through named environment variables; never commit a DSN, credential, prompt, body, raw endpoint, or raw data. Loopback provider fixtures only; no real upstream account.
- Drive the real HTTP server/router and real database; do not bypass admission, authorization, coordination, or settlement to make a cell faster. Correctness audits are part of the result, not a post-processing afterthought.
- Synchronize tests on observable database/fixture state with bounded timeouts; do not add fixed sleeps to make a flaky result pass. If a cell fails, attribute it to a layer and record it.
- If evidence points to a runtime/ceiling/default change, stop and propose a separate ADR under ADR-0039/ADR-0040; do not change production behavior inside this milestone. The observed M008 condition, supplied hardware/PostgreSQL service, and corrected binary closed the preflight path; residual degradation is recorded as a measured binding limit, not a capacity guarantee.
