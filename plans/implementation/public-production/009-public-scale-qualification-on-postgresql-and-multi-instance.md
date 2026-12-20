# Public Production Milestone 9 — Public-scale qualification on PostgreSQL and multi-instance

Status: blocked

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-9--public-scale-qualification-on-postgresql-and-multi-instance`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4 (storage topology; PostgreSQL only when explicitly configured), 13 (operator-public exposure and fail-closed gates), and 14 (settlement evidence).
- `plans/000-long-term-specification.md#5-performance-posture` — capacity and latency claims remain evidence-gated; no unmeasured guarantee.
- `plans/000-long-term-specification.md#6-non-goals` — no hosted multi-tenant control plane, no second routing/coordinator stack, no automatic runtime change.

Applicable ADRs:

- Proposed: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — accepted and implemented by `public-production` M006 before these runs.
- Proposed: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — accepted and implemented by `public-production` M007 before multi-node runs.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` — capacity facts and the evidence gate.
- Accepted: `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime or ceiling change on the measured evidence; fresh evidence and a separate accepted decision are required for any change.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement evidence remains authoritative.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite local topology unchanged.

Primary class: infrastructure

## 1. Objective

Extend the existing paced-stream and SQLite qualification tooling into a reproducible public-scale qualification matrix for a declared-public instance on single-node PostgreSQL and on a multi-process/multi-node PostgreSQL deployment. Measure per-node and fleet throughput, latency, error behavior, database contention and pool wait, shared-limit and lease overhead, failover behavior, and settlement correctness at 64, 256, and 1,024 client concurrency per node and at aggregate load across nodes.

The milestone records evidence and binding limits on representative Linux hardware with a real PostgreSQL service. It does not change production runtime flavour, transport ceilings, provider fan-in, admission ceilings, configuration defaults, or protocol behavior. Any proposed ceiling change must stop here and go through a separate accepted decision under `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`.

## 2. Why this milestone is blocked

Hard dependencies: `public-production` M008 must close (pending-request convergence at high concurrency). `public-production` M007 is closed through `plans/closure/public-production/007-status.md`, and `public-production` M006 and ADR-0043 are complete. At this baseline `public-production` M008 is conditionally closed with its Linux paced-stream condition still open. A run whose correctness assertions tolerate stranded pending reservations cannot distinguish a capacity result from the known convergence defect, and a public-scale run still needs representative Linux hardware and a real PostgreSQL service.

Operational dependencies: representative Linux hardware and a real PostgreSQL service. A virtualized developer host can supply functional evidence only; it cannot support a public serving-envelope claim. `public-deployment` M008 package D is also blocked on Linux hardware, and `scripts/qualification_sbc.py` is the physical-SBC runner, not a server/PostgreSQL runner. The qualification runner and matrix are therefore designed here but cannot produce the closure evidence until the hard dependency closes and an appropriate host and database service are available.

## 3. Current implementation evidence

- `scripts/qualification_sbc.py` is the sole physical-SBC runner. It is loopback-only, aggregate-only, and non-CI; it refuses to run unless Linux/aarch64 and a device-tree board model are visible. It records bounded scalar evidence and uses the fixtures under `tests/tooling/fixtures/qualification/`, including `sbc.toml`, `sbc-benchmark.toml`, and `sbc-benchmark-public.toml`. Its options include `--binary`, `--config-fixture`, `--benchmark-samples`, `--concurrency-workers`, `--concurrency-requests`, `--benchmark-principals`, `--benchmark-budget-mode`, `--competing-io-mib-per-second`, `--competing-io-max-mib`, `--stabilization-seconds`, and `--output`. It records the paced-stream fixture's own observed peak open streams, not a server-side connection count, and records the stabilization window used.
- `scripts/qualification_public_candidate_comparison.py` is non-shipping comparison tooling. It drives the runner twice, refuses any config fixture that does not declare `[deployment].capacity = "public"`, reports paired observed facts without a verdict, and sanitizes bounded scalar evidence: it limits string bytes, JSON depth and item count, and rejects sensitive key parts such as API keys, tokens, passwords, secrets, prompts, bodies, accounts, principals, authorization, URLs, addresses, hostnames, reasons, and messages.
- Retained evidence under `artifacts/qualification/deployment-capacity-m009/` and `plans/closure/deployment-capacity/009-status.md` records the prior comparison on a virtualized Linux guest. ADR-0040 records the measured positions: the shipped 1,024/1,024 transport ceilings, provider fan-in 32, a paced-stream fixture peak at or below 34, no transport refusal at the measured load, and 2,161 request rows with 7–35 left pending with an active reservation at client concurrency 1,024/1,025 across the tested arms and the baseline. No public serving envelope is published from that virtualized host.
- `plans/closure/public-deployment/008-status.md` records package D blocked because its runner is Linux-only and the development host is macOS; packages A, B, C, and E are implemented.
- `public-production` M006's plan defines the PostgreSQL backend, paired schema/migration authority, backend-neutral errors, and SQLite-only capability refusal. `public-production` M007's plan defines `[cluster].mode`, shared coordination ports, shared limits/caps, capacity permits, node/leader leases with fencing, singleton task leadership, and cluster refusal of node-local personal-upstream mutation. `public-production` M008's plan defines the convergence repair and deterministic regression tests.
- `rust/src/main.rs` still creates one Tokio `current_thread` runtime; `rust/src/server/mod.rs` still sets `max_connections(1024)` and `max_in_flight_requests(1024)`. No runtime or ceiling change is authorized by this milestone.
- The non-shipping `scripts/qualification_public_scale.py` runner and fixtures under `tests/tooling/fixtures/qualification/public-scale-*.toml` now produce a 51-cell matrix across SQLite single, PostgreSQL single, and PostgreSQL multi, with finite and paced-stream workloads, concurrency levels, load shapes, and failure scenarios. `--functional-only` validates rendered fixtures with the shipped config parser, runs a SQLite health smoke only, and stops PostgreSQL before any database connection. Retained host reports and the evidence index are under `artifacts/qualification/public-production-m009/`: all 51 cells stay `blocked` on representative Linux hardware, the SQLite health smoke is marked functional-only, and both PostgreSQL fixtures pass parser validation without a database connection. No capacity or serving-envelope claim is published.
- `docs/deployment.md` carries the public-scale qualification boundary and links the retained evidence index; the PostgreSQL run remains blocked on representative Linux hardware and a real PostgreSQL service.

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
- Every report is reproducible from the recorded commit, binary SHA-256, fixture SHA-256, host hardware/OS/kernel, PostgreSQL version and relevant non-secret configuration, topology (single host multi-process or multi-host), node count, concurrency, workload profile, and stabilization window.
- Correctness tests and harness synchronization use observable fixture boundaries or database state with bounded timeouts. Fixed millisecond sleeps and yield-count loops do not establish correctness. A runner timing window is labelled and recorded as a measurement window, never used to guess a state transition.
- No capacity claim is broader than the measured hardware, PostgreSQL configuration, network, topology, and workload. Measurements from a virtualized host are functional evidence only and are never published as a serving envelope.

## 5. Scope

### In scope

- Extend the non-shipping qualification tooling to a public-scale matrix for SQLite regression, single-node PostgreSQL, and multi-process/multi-node PostgreSQL. Preserve `scripts/qualification_sbc.py` as the sole physical-SBC runner and do not weaken its Linux/aarch64/device-tree refusal.
- Workload matrix: finite and open-stream paced workloads at 64, 256, and 1,024 client concurrency per node and aggregate load across nodes; shared admission fairness, token-rate, per-principal/member limits, raw-body budgets, registration/invitation/login throttles, and capacity caps enabled as configured; authenticated members, plans, budgets, ledger postings, settlement, and payment-boundary configuration present without an external payment service.
- Failure and contention scenarios: node stop/kill and lease expiry/fencing, leader failover, PostgreSQL outage and restart, pool saturation, lock/pool wait, database connection limits, client disconnect/cancellation, backpressure, and provider-fixture failure/timeout. Multi-host network partition is included when the host environment supports it; otherwise it is recorded as not measured.
- Measurements: per-node and fleet throughput, latency and time-to-first-token where the instance exposes it, error and refusal counts, database connection/pool/lock wait and contention, shared-limit and lease overhead, capacity-permit acquisition/release and expired permits, request/pending/reservation counts, settlement/ledger reconciliation, and background-task leader state.
- Sanitized machine-readable artifacts, a narrative evidence index, a failure/layer analysis, and operator capacity notes that state the measured topology, configuration, limits, and binding constraints.
- Documentation of the qualification procedure, evidence interpretation, and operator-owned PostgreSQL/load-balancer/TLS responsibilities.

### Explicitly out of scope

- Any production runtime flavour, transport ceiling, provider fan-in, admission/rate default, HTTP timeout/retry, streaming bridge, or routing-lock change.
- Changing SQLite topology or adding a rollback path for SQLite. No automatic SQLite-to-PostgreSQL data migration or dual write.
- A new coordination service, external queue/cache, cluster manager, or cross-node stream forwarding.
- PostgreSQL HA, backup, restore, point-in-time recovery, replication tuning, or database provisioning implementation; these are operator-owned.
- Load balancer, TLS termination, WAF/CDN, DNS, provider quota provisioning, or external payment-service operation.
- New public API routes, public figures, disclosure fields, status codes, or provider protocol behavior.
- Replacing or duplicating `scripts/qualification_sbc.py`'s physical-SBC qualification or closing `public-deployment` M008.
- A universal throughput, concurrency, availability, or latency guarantee from a limited hardware/configuration matrix.

## 6. Required production changes

No shipped runtime code, schema, migration, protocol, or configuration default changes are required. The following non-shipping tooling, fixtures, artifacts, and operator documentation are required:

- **Public-scale qualification runner and matrix.** Add a non-shipping runner (for example `scripts/qualification_public_scale.py`) or a clearly separated mode in the existing non-shipping comparison tooling that orchestrates one or more shipped `eggpool` release processes against a shared PostgreSQL database, or drives operator-provided node endpoints. Do not overload the physical-SBC runner's target refusal. The runner must record the exact command line, commit, binary SHA-256, fixture SHA-256, host hardware/OS/kernel, PostgreSQL version and non-secret settings, topology, node count, concurrency, workload, and stabilization window into each report.
- **Fixtures.** Add public-posture qualification fixtures for single-node PostgreSQL and multi mode under `tests/tooling/fixtures/qualification/`. Each fixture declares `[deployment].capacity = "public"`, an operator-public deployment profile, a declared public origin via `[registration].base_url`, the backend configuration introduced by `public-production` M006, the cluster configuration introduced by `public-production` M007 where applicable, loopback provider fixtures, and test principals/roles. Secrets and DSNs come from named environment variables; no fixture carries a real credential. Do not invent configuration leaves ahead of M006/M007; validate the fixtures against the shipped config parser.
- **Workload and failure harness.** Drive the shipped server through its real HTTP surface, not a bypassed handler. Include finite and paced-stream workloads, controlled open-stream counts, client disconnect/backpressure, deterministic upstream failure/delay, process stop/kill for a node, PostgreSQL service stop/restart when the operator provides control, and shared-limit/cap exercises. Synchronize correctness checks on observable database rows, reservation state, ledger state, lease state, or request completion boundaries with bounded timeouts; label measurement windows but never use fixed sleeps to decide correctness.
- **Correctness audit.** After each cell, reconcile ledger postings and balance cache, settlement records and outbound delivery state, plan periods and credits, pending request rows and active reservations, capacity permits, background-task leaders, and shared-limit outcomes. A mismatch fails the cell even if throughput and latency meet expectations. Record any stranded reservation, double posting, duplicate grant, lost settlement, stale leader, or over-limit admission with its category and bounded counts, never with raw data.
- **Sanitized artifacts and evidence index.** Reuse or share the comparison tooling's bounded scalar sanitizer and limits rather than writing a second unconstrained serializer. Store machine-readable reports under `artifacts/qualification/public-production-m009/`, with a README index that names the commit, binary, fixtures, host, PostgreSQL version/configuration, topology, workload matrix, and each cell's `pass`, `fail`, `blocked`, or `not run` disposition. Keep only bounded scalars and safe names; do not retain credentials, prompts, bodies, raw URLs, raw addresses, or raw database errors.
- **Operator documentation.** Add a deployment-guide section explaining how to reproduce the matrix, what each topology and workload means, what the binding constraints were for the measured configuration, and that PostgreSQL HA/backup/load-balancer/TLS remain operator-owned. State that no capacity guarantee exceeds the measured hardware and topology.
- **Defect boundary.** If a run exposes a correctness or capacity defect in `public-production` M006, `public-production` M007, or `public-production` M008, stop and register a corrective plan under the owning milestone rather than fixing production behavior inside this qualification plan. If the evidence suggests a ceiling or runtime change, stop and write a separate ADR with a paired comparison under ADR-0039/ADR-0040.

## 7. Ordered work packages

### Work package A — Matrix, runner contract, and sanitized artifact schema

Intent: define a reproducible public-scale matrix and runner without creating a second server or overloading the physical-SBC gate.

Required changes:

- Specify the topology/workload matrix: SQLite single-node regression, PostgreSQL single-node, and PostgreSQL multi-process/multi-node (minimum two nodes; three when leader failover sampling is available); finite and open-stream workloads; 64, 256, and 1,024 client concurrency per node plus aggregate load; shared limits/caps enabled; auth, plans, budgets, ledger, settlement, and payment-boundary configuration present without an external service.
- Define the report schema and cell fields: commit, binary hash, fixture hash, host hardware/OS/kernel, PostgreSQL version and non-secret configuration, topology and node identities, concurrency, workload, stabilization window, per-node and fleet metrics, correctness audit fields, and disposition. Reuse the existing sanitizer's sensitive-key rules and bounds.
- Add the fixture files and parser validation. The runner must refuse a fixture that does not declare `[deployment].capacity = "public"` where public posture is required, refuse multi mode without PostgreSQL, refuse a path that would fall back to SQLite, and refuse to print a secret or DSN value.
- Record the exact invocation template in the evidence index; work package E fills actual results.

Acceptance evidence: tooling tests validate the matrix cells, fixture declarations, report schema, sanitization, and refusal paths; a functional dry-run or `--help` demonstrates the command surface; no production binary or configuration default changed.

### Work package B — SQLite regression and single-node PostgreSQL baseline

Intent: establish a correctness and performance baseline on the shipped local store and a single-node PostgreSQL instance.

Required changes:

- Run SQLite regression at the same public posture with the existing physical/server runner as available, and run single-node PostgreSQL at 64, 256, and 1,024 per-node client concurrency for finite and paced-stream workloads. Keep the host class and PostgreSQL configuration recorded.
- Measure per-node latency, time-to-first-token where available, throughput, error/refusal counts, database pool/lock wait, shared-limit overhead, and request/reservation state. Verify schema/migration parity and that SQLite-only checkpoint/backup paths are refused under PostgreSQL.
- Audit settlement/ledger/balance consistency and pending-request convergence after each cell. Do not accept a cell whose correctness audit fails even if performance is higher.

Acceptance evidence: reports exist for every matrix cell with the exact host, PostgreSQL version/configuration, and disposition; correctness audits pass or name the failure; the evidence index records any cell that could not be run. No capacity claim is made beyond these cells.

### Work package C — Multi-instance public qualification

Intent: measure fleet behavior and prove the shared coordination and task leadership under load and failure.

Required changes:

- Run at least two PostgreSQL nodes sharing one database (three if available for leader failover sampling). Keep node identities, config/secret parity, and database connection limits recorded. Use the real operator-public config and shared coordination ports from `public-production` M007.
- Verify fleet-wide admission fairness/token/request/member/raw-body/per-principal and registration/invitation/login throttles, capacity permits and member-tier concurrency, health/quota visibility, cross-node sessions and admin/CSRF flows, and the refusal of node-local personal-upstream mutation. Record actual partition/lease semantics rather than claiming exact bounds where overlap is documented.
- Exercise process stop/kill of a node, leader failover, lease expiry/fencing, PostgreSQL outage/restart, pool saturation, and client cancellation/backpressure. Verify no new admissions from a lapsed node, one leader per deployment-wide task, no duplicate event identity for node-local flush, and recovery/reconciliation after the outage.
- Audit ledger/balance/settlement/posting/permit/pending-reservation correctness across nodes. Assert no double post, lost settlement, duplicate credit, unauthorized admission, or cross-node stream forwarding.

Acceptance evidence: reports show per-node and fleet metrics and all correctness audits; failure scenarios record observed lease/failover/recovery behavior; any unmeasured or failed cell is truthful; no runtime or ceiling change is made.

### Work package D — Binding-limit and layer analysis

Intent: explain what limits the measured system rather than reporting only aggregate numbers.

Required changes:

- Analyze PostgreSQL connection/pool wait, lock wait, transaction/statement latency, CPU/memory/network saturation, provider fixture limits, Node connection ceilings, shared-limit/lease overhead, and any admission refusals. Identify whether the binding limit is database, application CPU, network, provider fan-in, client load generator, or coordination overhead.
- Record where throughput, latency, error rate, failover time, or reconciliation time degrades and where the measurement does not support extrapolation. Distinguish per-node physical limits from deployment-wide shared limits. Do not project fleet capacity linearly without measured evidence.
- Produce a failure/layer narrative alongside the machine-readable reports, using only sanitized facts and bounded classifications.

Acceptance evidence: evidence index names the measured binding limits and unmeasured cells for each topology/configuration; the narrative makes no universal guarantee and does not claim a ceiling change.

### Work package E — Documentation, verification, and closure

Intent: make the qualification reproducible for an operator and close the milestone against executed evidence.

Required changes:

- Update `docs/deployment.md` with the qualification procedure, topology/configuration interpretation, measured limits, and operator-owned PostgreSQL/load-balancer/TLS responsibilities; update architecture deep dives only where the shipped qualification boundary is described.
- Run the full default/no-default check, strict Clippy, serial workspace suite, tooling suite, and release-doc validation. Record exact commands and results in the closure record and evidence index; do not claim a command that was not run.
- If any measured result justifies a runtime/ceiling/default change, stop and propose a separate ADR under ADR-0039/ADR-0040; otherwise leave production behavior unchanged.

Acceptance evidence: all reports and the evidence index are reproducible and sanitized; correctness audits pass; full gates pass or are truthfully reported; closure record, roadmap, and registry are updated; no unsupported serving-envelope claim is published.

## 8. Failure, cancellation, restart, contention semantics

- **Preflight refusal.** If the host is not representative Linux hardware or the PostgreSQL service is unavailable or misconfigured, the affected cells are `blocked` or `not run`; a virtualized developer-host run is labelled functional-only and never closes this milestone.
- **Node stop/kill.** The node's admitted streams fail at the client as defined by the shipping behavior; its leases expire and are fenced; new admissions from the lapsed node stop; permits expire; surviving nodes continue while PostgreSQL is available. Pending requests are reconciled within the `public-production` M008 bound and settle exactly once.
- **Leader failure/failover.** A stopped leader's lease expires and a surviving node takes the deployment-wide task with a higher fencing epoch. Two leaders must not write as leader simultaneously; duplicate task attempts are fenced or idempotent. A node that cannot reach the database or renewal channel fails closed for leadership and admission.
- **PostgreSQL outage/restart.** During the outage, strict budget/ledger/admission decisions fail closed rather than using a cache or SQLite fallback. No transaction is held across a provider stream or a long client wait. After restart, reconciliation and finalization drain within their bounded window, with no duplicate posting, lost settlement, negative balance, or stranded reservation.
- **Contention/pool saturation.** Pool wait, lock wait, and admission refusals are recorded with bounded categories; the runner does not retry forever or hide failures. Database errors never become a successful charge or an invented authorization. No capacity claim is made from a saturated or failed cell.
- **Client disconnect/cancellation/backpressure.** The shipping stream/execution owner observes cancellation, stops upstream work, records the terminal outcome, and settles only incurred usage. The qualification runner records the result and audits that no reservation or pending row remains after the convergence bound.
- **Runner interruption/timeout.** The runner terminates and reaps every child node it started, records any incomplete cell as `not run` or `blocked` with the reason category, and does not publish a partial report as a pass. A rerun starts from a clean database or fixture snapshot and records that fact.
- **Sanitization failure.** If an artifact would contain a secret, credential, DSN, prompt, body, raw endpoint, or raw address, the run stops and the artifact is not written; the failure is corrected in the sanitizer before publication.
- **Correctness audit mismatch.** A settlement, ledger, balance, permit, leader, or pending-reservation mismatch fails the cell and may stop the matrix. It is never averaged away or reported as a performance-only result.

## 9. Compatibility and migration

- No production schema migration, configuration leaf, protocol change, HTTP status change, or runtime default. Fixtures use the backend and cluster configuration that `public-production` M006 and `public-production` M007 ship; no new leaf is invented here.
- SQLite local behavior and schema remain unchanged. PostgreSQL and multi-instance runs use the explicit backend/cluster configuration; there is no automatic SQLite-to-PostgreSQL migration and no dual-write path.
- Qualification tooling is non-shipping, non-CI, and operator-run. It does not become a runtime dependency; the shipped binary contains no Python runtime fallback. Artifacts live under `artifacts/qualification/` and are sanitized.
- Rollback removes the new tooling/artifacts and leaves production untouched. No production database downgrade is performed or claimed. The operator owns PostgreSQL backup, restore, HA, and upgrade.
- Existing qualification evidence and closure records remain immutable. Any earlier claim that this matrix supersedes is recorded as a new qualification report, not by rewriting history.

## 10. Required tests

- Tooling tests for matrix generation, fixture parsing, declared-public posture requirement, topology/config validation, report schema, cell disposition vocabulary, and refusal of a multi-mode SQLite or local/inherit combination.
- Sanitization tests with seeded secrets, bearer tokens, DSNs, prompt/body strings, raw URLs, raw addresses, and sensitive key names; assert bounded strings, depth, and item counts; assert no value is echoed. Include a test that a sanitizer failure prevents artifact publication.
- Runner tests for process orchestration and cleanup on timeout/interruption, child reaping, unique node identity/ports/temp directories, incomplete-cell recording, and no inherited process. Functional smoke tests may run on a non-representative host only when labelled functional-only and must never be accepted as qualification evidence.
- Correctness audit tests using observable fixture/database state: balanced ledger/postings, no duplicate credit, no lost settlement, no stranded pending reservation after the bound, one deployment-wide leader, bounded capacity permits, shared limits not multiplied, database outage fail-closed, and node lease loss fencing. Synchronize on barriers/state with bounded timeouts; no fixed sleeps for correctness.
- Qualification matrix execution on representative Linux hardware and a real PostgreSQL service at 64, 256, and 1,024 per-node concurrency for finite and open-stream workloads on SQLite regression, single-node PostgreSQL, and multi-node PostgreSQL; include the failure scenarios named in scope and record any cell that cannot be run.
- Existing Rust suites remain green, including the `public-production` M006 backend/contract/schema tests, `public-production` M007 multi-instance tests, and `public-production` M008 convergence regression tests; run full default/no-default checks, strict Clippy, and the serial workspace suite.
- Tooling guards: `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`, release-doc validation, and any planning/milestone guards.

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

Also run the qualification runner's own `--help` and the exact matrix invocation recorded by work package A; the exact invocation, host, PostgreSQL service, commit, and binary/fixture hashes must be recorded verbatim in the evidence index and closure record. Run `cargo build --manifest-path rust/Cargo.toml --locked --release` for the measured binary when dependencies/features are unchanged. Do not hand-edit a report or claim a command that was not actually run.

## 12. Documentation updates

- `docs/deployment.md` — add the public-scale qualification procedure, topology/configuration matrix, measured limits/binding constraints, interpretation, and operator-owned PostgreSQL/load-balancer/TLS/backup responsibilities.
- `architecture/deep-dive-deployment.md` and `architecture/deep-dive-database.md` (and `architecture/deep-dive-background.md` if task leadership/lease behavior is described) — state that qualification is non-shipping and evidence-gated, without claiming a new capacity envelope or changing the shipped ceilings.
- `plans/closure/public-production/009-status.md` on closure; update `plans/subsystems/public-production-roadmap.md` `12 and status header, and `plans/registry.md`, in the same closure commit.
- `artifacts/qualification/public-production-m009/README.md` — evidence index with exact commands, host, PostgreSQL version/configuration, fixtures, commit, binary hash, matrix cells, dispositions, and binding-limit notes.

## 13. Acceptance criteria

- Runs cover SQLite regression, single-node PostgreSQL, and multi-node PostgreSQL at 64, 256, and 1,024 client concurrency per node and aggregate load across nodes, with finite and open-stream workloads, shared limits/caps enabled, auth/budget/plan/ledger/settlement active, and failure/lease scenarios as available.
- Every run records its exact commit, binary/fixture hashes, host hardware/OS/kernel, PostgreSQL version and non-secret configuration, topology, node count, workload, and stabilization window; a virtualized host produces functional-only evidence and no serving-envelope claim.
- Correctness audits show no double-spend, no lost settlement, no duplicate posting/credit, no unauthorized admission, one deployment-wide task leader, bounded capacity permits with documented partition overlap, shared limits enforced deployment-wide, PostgreSQL outage fail-closed, and node failure lease expiry/fencing with reconciliation within the `public-production` M008 bound.
- Evidence records where throughput, latency, error rate, failover, or reconciliation degrades and names the binding limits and unmeasured cells; no guarantee exceeds measured evidence.
- All artifacts are sanitized and bounded, with no secret, credential, DSN, prompt, body, raw endpoint, raw address, upstream account, or provider payload; no published capacity claim is unsupported by the reports.
- Full default/no-default check, strict Clippy, serial workspace suite, tooling suite, release-doc validation, and reproduction commands pass; closure record, roadmap, and registry are consistent, with no runtime/ceiling change unless separately accepted under ADR-0039/ADR-0040.

## 14. Stop conditions

Stop and report rather than improvise when:

- `public-production` M008 has not fully closed, or `public-production` M006 or ADR-0043 is incomplete; do not qualify a missing fixed-convergence system.
- representative Linux hardware or a PostgreSQL service is unavailable; do not present a virtualized host or loopback SQLite run as public-scale qualification.
- a run requires a runtime flavour, transport ceiling, provider fan-in, admission default, rate default, or request-path change; write a separate ADR with a paired comparison under ADR-0039/ADR-0040 instead.
- the solution would add a second routing/coordinator core, a qualification-only server path, a new coordination service, cross-node stream forwarding, or a SQLite fallback; do not build it into qualification tooling.
- the matrix needs a schema migration or configuration leaf beyond `public-production` M006/M007; stop and register the owning corrective/implementation work.
- an artifact would contain a secret, credential, DSN, prompt, body, raw endpoint, or raw address; fix the sanitizer or stop publication.
- a correctness audit fails, a lease permits two leaders, a settlement double-posts or is lost, a reservation remains stranded beyond the bound, or a cell cannot be attributed; do not publish it as a capacity result.
- a capacity/latency/availability guarantee would be broader than the measured hardware/config/topology; do not publish it.

## 15. Closure evidence required

- Complete matrix reports and evidence index for SQLite regression, single-node PostgreSQL, and multi-node PostgreSQL at the named concurrencies/workloads, with exact commit/binary/fixture hashes, host hardware/OS/kernel, PostgreSQL version/configuration, topology, and per-cell dispositions.
- Correctness audit results for settlement, ledger, balance, budgets, credits, permits, leaders, shared limits, pending requests/reservations, outage fail-closed, lease expiry/fencing, and node failure, including any failed/blocked/not-run cell.
- Binding-limit and layer analysis with per-node and fleet metrics, database contention/pool wait, shared-limit/lease overhead, failure/recovery observations, and a statement of what the measurements do not support.
- Exact commands run and their results, truthfully labelled local/CI/host; full default/no-default checks, strict Clippy, serial workspace suite, tooling suite, and release-doc validation.
- Sanitization review evidence and confirmation no secret/raw data entered artifacts; operator deployment-guide updates; closure record, roadmap/registry updates; confirmation that no runtime/ceiling/default change was made without a separate accepted ADR.

## 16. Handoff notes

- Start from the recorded matrix and reuse the existing sanitizer/evidence discipline; do not invent a new evidence format or a second qualification runner that bypasses the physical-SBC refusal. Keep `scripts/qualification_sbc.py` as the sole physical-SBC runner.
- Get the hard dependencies and host/service prerequisites in place first. A functional run on a virtualized host is useful for orchestration bugs only; label it functional-only and never turn it into a serving-envelope claim.
- Supply PostgreSQL connection details and credentials only through named environment variables; never commit a DSN, credential, prompt, body, raw endpoint, or raw data. Loopback provider fixtures only; no real upstream account.
- Drive the real HTTP server/router and real database; do not bypass admission, authorization, coordination, or settlement to make a cell faster. Correctness audits are part of the result, not a post-processing afterthought.
- Synchronize tests on observable database/fixture state with bounded timeouts; do not add fixed sleeps to make a flaky result pass. If a cell fails, attribute it to a layer and record it.
- If evidence points to a runtime/ceiling/default change, stop and propose a separate ADR under ADR-0039/ADR-0040; do not change production behavior inside this milestone. `public-production` M009 cannot close while its hard dependencies are open.
