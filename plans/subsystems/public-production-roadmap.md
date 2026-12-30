# Public Production Roadmap

Status: active

Long-term references:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 4, 13, and 14)
- `plans/000-long-term-specification.md#5-performance-posture`
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Related ADRs:

- Accepted: `plans/adrs/ADR-0041-retire-upstream-redistribution-attestation.md`
  (retire the unverifiable redistribution attestation; keep concrete enabled-
  account prerequisites).
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`
  (one persistence contract and schema authority, SQLite local, PostgreSQL
  public).
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md`
  (explicit multi-instance public mode over shared PostgreSQL state; unchanged
  routing core).
- Accepted: `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (deployment profile separation, fail-closed exposure, operator-owned ingress;
  decision 3 is superseded by ADR-0041).
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`
  (settlement evidence and operator payment boundary).
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md`
  (SQLite one connection/gate/worker on WAL/NORMAL).
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md`
  (capacity facts and evidence gate).
- Accepted: `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`
  (no runtime or ceiling change on the measured evidence).

## 1. Purpose and ownership boundary

This subsystem owns the gap between the public-deployment features that already
exist and a public service that can grow to thousands of concurrent users
without forking the routing core or abandoning SQLite for local and on-premise
installations. It owns:

- retirement of the upstream redistribution attestation and the replacement of
  its prerequisite with a factual enabled-account condition;
- the backend-neutral persistence contract, the single logical schema authority,
  the port of embedded SQL to typed repository operations, and the PostgreSQL
  backend;
- explicit multi-instance public serving over shared PostgreSQL state, including
  shared rate/fairness/abuse limits, shared capacity permits, shared
  health/quota visibility, singleton background-task leadership, and the
  multi-mode refusal of member self-service personal-upstream mutation while
  active administrator/operator/CLI provisioning and removal remain available;
- high-concurrency request-convergence correctness and public-scale
  qualification on SQLite (regression), PostgreSQL, and multi-instance topology;
- repository-side qualification and closure of the security-hardening, payment-
  boundary, and presentation milestones that were implemented but not yet closed,
  without pretending upstream-blocked decisions are resolved;
- capacity remediation from the current-HEAD audit: shared admission and
  authentication lock scope, bounded concurrent settlement/top-up delivery
  drain, bounded global-task leader failover, bounded operator and billing
  summary reads, financial write-path lock consolidation, and current-HEAD
  cross-surface capacity qualification (M032–M038).

It consumes, and does not own:

- `rust/src/deployment.rs`, `rust/src/config.rs`, and
  `rust/src/routing/eligibility.rs` — profile prerequisites, configuration,
  and account eligibility. Milestone 1 changes the attestation input; routing
  selection semantics otherwise stay with the routing-selection and
  routing-policy-capacity owners.
- `rust/src/db/` and every domain repository — storage mechanics and schema
  ownership move behind the persistence contract; domain concepts such as
  budgets, billing settlement, identity, and site content stay with their
  existing owners.
- `rust/src/request/`, `rust/src/registration.rs`,
  `rust/src/web_session.rs`, `rust/src/health/`, `rust/src/quota/`, and
  `rust/src/model_router.rs` — admission, abuse, health, quota, and affinity
  logic. This subsystem adds coordination ports and shared implementations; it
  does not fork the routing algorithm or scoring behavior.
- `rust/src/coordinator/` and `rust/src/server/` — request lifecycle,
  finalization, and wire behavior. Milestone 8 repairs convergence in the
  existing owners; no second coordinator is added.
- `rust/src/task_supervisor.rs` and background owners — task inventory,
  leases, and leader ownership; each task's business behavior stays with its
  owner.
- `rust/src/personal_upstream.rs` and `rust/src/operations/config_mutation.rs`
  — personal-upstream grants, bindings, and node-local file writes. Multi mode
  refuses member self-service mutation; administrator/operator/CLI add/remove
  with `require_self_service: false` remains available. Account policy stays
  with on-prem user access.
- `public-deployment` M008 and `deployment-capacity` M009 qualification
  harnesses and evidence — extended by Milestone 9, not replaced.

It must not own: TLS termination, WAF/CDN, load balancer, DNS, or PostgreSQL
HA/backup operations (operator-owned); payment instruments, cardholder data, or
an external billing service; a hosted multi-tenant control plane or SSO/IAM;
provider protocol codecs or provider transport; routing selection policy
changes; runtime flavour or transport ceiling changes without a separate
accepted decision after evidence; automatic SQLite-to-PostgreSQL data migration;
or a new public route, public figure, or disclosure.

## 2. Work classification

### Invariants

- `local` is default and unchanged. Public profiles and cluster mode are inert
  unless explicitly selected and fully configured; every missing prerequisite
  fails closed with a diagnostic naming the missing condition.
- One routing/eligibility/coordinator/wire/billing core serves local, single-node
  public, and multi-instance public deployments. Only coordination and storage
  adapters differ.
- SQLite keeps one connection, one serialized gate, and one worker on
  WAL/NORMAL. PostgreSQL is explicit and never silently falls back to SQLite.
- Budgets, prepaid balances, ledger postings, plan allowances, credit grants,
  settlements, and authorization are strictly transactional in the database; no
  lease or cache decides a monetary or authorization outcome.
- No secret appears in configuration files, logs, error bodies, diagnostics, or
  the database. A PostgreSQL URL is read from a named environment variable.
- Deployment-wide safety limits are enforced deployment-wide in multi mode;
  per-node physical limits are labelled per node.
- Runtime flavour and the 1,024/1,024 transport ceilings stay unchanged unless a
  fresh comparison under the public multi-instance posture is accepted by a new
  ADR under the ADR-0039 and ADR-0040 gate.
- Public HTML stays server-rendered, script-free, and under the public content
  security policy; no disclosure boundary, route, or stored vocabulary changes.

### Capabilities

- Public profiles start with a concrete enabled-account prerequisite and no
  unverifiable legal attestation; member personal accounts are eligible when
  their real gates allow them.
- An operator can select a PostgreSQL backend for a single-node public instance
  without changing SQLite local deployments or the routing core.
- An operator can select multi-instance public serving behind one load balancer
  and shared PostgreSQL database, with fleet-wide limits, caps, budgets,
  ledger, sessions, policies, and background-task leadership.
- A high-concurrency public instance converges every admitted request to a
  terminal state without stranded reservations, and its measured capacity is
  evidence-backed.

### Infrastructure

- Backend-neutral typed persistence contract, logical schema manifest, behavior
  contract suite, paired migration authority, PostgreSQL adapter, migration
  lock, and SQLite-only maintenance isolation.
- Coordination ports with local in-memory and PostgreSQL shared implementations,
  node leases with fencing epochs, leader leases for global tasks, and shared
  health/quota invalidation.
- Request-lifecycle convergence fix in the existing coordinator, stream, and
  reconciliation owners.
- Qualifiable deployment, task, and lease diagnostics without secrets.

### Polish

- Operator deployment documentation for PostgreSQL, multi-instance topology,
  backups/HA boundaries, personal-upstream limitation, scaling, and failure
  behavior.
- Reproducible qualification procedure and evidence templates; closure records
  for already-implemented security, billing, and presentation milestones that
  were not yet closed.

## 3. Non-goals

- No hosted SaaS, multi-organization tenancy, SSO/IAM, or vendor control plane.
- No payment processor, cardholder data, or merchant-of-record function; the
  ADR-0014 settlement boundary and operator payment boundary stay in place.
- No TLS, ACME, WAF, CDN, load-balancer, DNS, or PostgreSQL HA/backup
  implementation inside EggPool.
- No Redis/Valkey, message queue, or service discovery as a new deployment
  dependency for this workstream.
- No SQL transpiler or SQLite-to-PostgreSQL automatic data conversion.
- No cross-node streaming take-over or request forwarding; an SSE response stays
  on the node that admitted it.
- No transparent distribution of file configuration or secret material across
  nodes.
- No runtime flavour or transport ceiling change; no change to the upstream
  fan-in prerequisite without measured evidence.
- No rewrite of provider transport, wire codecs, routing selection policy, or
  public presentation design, except the explicit corrective/closure milestones
  already scoped to existing plans.
- No new cap kind, queue, admission refusal, schema column, configuration leaf,
  or routing score in the closed `routing-policy-capacity` M003 vocabulary; no
  semaphore in `providers/client_pool.rs`; no reuse of
  `routing.inflight_penalty` as a cap or queue.
- No public provider fan-in, admission default, runtime flavour, or transport
  ceiling change and no capacity claim without fresh representative-hardware
  evidence and a separate accepted ADR under ADR-0039/ADR-0040.
- Diagnostic read models are never authority and never repair state; strict
  monetary and authorization state stays transactional and is never lease-cached.
- The new cross-surface qualification mode preserves the existing 51-cell
  `--run-matrix` contract, historical M009/M020 evidence, and the untouched
  `scripts/qualification_sbc.py` physical-SBC runner.

## 4. Current state

Repository baseline for the evidence below is `6f0b158c`.

- **Attestation is self-assertion with a live defect.** `redistribution_approved`
  is a per-account boolean in `rust/src/config.rs`, required by
  `rust/src/deployment.rs` through `attested_account_count` for both
  operator-public profiles and enforced in selection by
  `rust/src/routing/eligibility.rs`. It is not verified against any upstream
  contract. The personal-upstream path writes accounts without the flag
  (`rust/src/operations/config_mutation.rs::personal_account_text` called from
  `rust/src/personal_upstream.rs`), so on public profiles member-personal
  accounts are excluded as `redistribution_unattested`. The
  `public-deployment` M004 records and tests pin the current behavior.
- **SQLite is the only backend and is embedded throughout the codebase.**
  `rust/src/db/connection.rs` owns one `tokio_rusqlite` connection behind a
  serialized gate; 51 source files call `Database` with roughly 840 SQL-bearing
  lines, 87 immutable migrations, 51 triggers, and SQLite-specific expressions
  and schema shapes. `rust/assets/db/migrations/checksums.json` and
  `rust/build.rs` pin the migration inventory.
- **Public limits and coordination state are process-local.** Admission fairness
  (`rust/src/request/admission_fairness.rs`; public defaults 120 requests/minute
  per principal and 180,000/minute globally), token rate
  (`rust/src/request/token_rate.rs`), raw-body budget
  (`rust/src/request/resource_budget.rs`, 512 MiB process aggregate and a
  per-principal share), registration/invitation/login-failure throttles
  (`rust/src/registration.rs`, `rust/src/web_session.rs`), health and quota
  state (`rust/src/health/`, `rust/src/quota/`), and advisory affinity
  (`rust/src/model_router.rs`) live in process memory or per-generation
  hydrations. Durable health rows exist, but cross-node visibility is not part
  of a shared refresh contract.
- **Request concurrency has one unresolved convergence failure.** ADR-0040
  records that on a virtualized Linux guest at client concurrency 1,024 and
  1,025, across all tested runtime/ceiling arms and the pristine baseline, 7-35
  requests remained pending with an active reservation. The transport and
  runtime evidence supports no change; the pending-request cause is unresolved.
  `coordinator-lifecycle` M002 made the in-process finalization supervisor
  lossless and explicitly left attribution of those pending rows unproven.
  `public-production` M008 then fixed the cancelled-waiter ownership gap in
  finalization registration and is conditionally closed through
  `plans/closure/public-production/008-status.md`: its deterministic
  regression fails on baseline and passes after the fix, while the Linux
  1,024/1,025 paced-stream reproduction and exact historical attribution
  remain the named condition.
- **Billing and budgets serialize behind SQLite today.** The ledger uses
  append-only postings and a trigger-maintained balance cache
  (`rust/src/billing/ledger.rs`, migration v75); budgets, settlement, plan
  periods, and prepaid splits use transactions (`rust/src/user_budget.rs`,
  `rust/src/instance_budget.rs`, `rust/src/billing/settlement.rs`). Concurrent
  PostgreSQL sessions will require explicit atomic commands and locking; SQLite's
  single gate currently masks caller-side check-then-act races.
- **Background work is process-local; personal-upstream files are node-local.**
  `rust/src/task_supervisor.rs` runs catalog refresh, retention cleanup,
  metrics/security-event flush, SQLite checkpoint/backup, update checks, and
  billing/top-up delivery per process. `rust/src/personal_upstream.rs` plus
  `rust/src/operations/config_mutation.rs` mutate one node's config and env
  files. Multi mode refuses member self-service add/remove; the active
  administrator/operator/CLI may still provision and remove with
  `require_self_service: false`. The operator must keep those config and `.env`
  files equivalent on every node. `routing-policy-capacity` M003's concurrency
  caps and queue are explicitly process-local/out of cross-process scope.
- **Existing evidence and closure gaps remain.** `public-deployment` M008 is
  blocked on representative Linux hardware; `public-deployment` M010 is
  conditionally closed on a real operator-side billing run, while
  `public-production` M011 is closed through
  `plans/closure/public-production/011-status.md` with route-level HTTP evidence
  and the sanitized operator procedure; `public-production` M010 is closed
  through `plans/closure/public-production/010-status.md`, recording the
  `security-hardening` closure sweep — M001–M005 and M009 closed, M007
  conditionally closed on disposable Linux systemd evidence, and M006/M008
  blocked with decision briefs; `public-deployment` M061 and
  `public-deployment` M062, `dashboard` M016, and `on-prem-user-access`
  M025 are implemented but not closed.

### Capacity audit reopening (baseline `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979`)

A repository capacity audit at baseline `a04f3576` found that EggPool is not
currently qualified as a high-capacity/high-concurrency public inference router,
while its request-convergence and correctness invariants held under the
existing concurrency tests. The audit did not change closed M001–M031 history;
it registers capacity remediation M032–M038 and reopens this roadmap.

- **Declared posture and defaults.** `rust/src/deployment.rs` requires a
  physical provider fan-in of at least 64, enabled-provider pool timeout at most
  10 s, and at least one positive admission rate; `declared_capacity_scenario`
  is illustrative, not a measurement. Public defaults remain 120 req/min per
  principal and 180,000/min global, raw body 512 MiB/process and 64 MiB/principal,
  database pool 8 (range 1–64), provider `max_connections` 32 (range 1–1024),
  pool timeout 30 s, request body 10 MiB, billing timeout 10 s, settlement batch
  32 (max 128), top-up batch 16, delivery/top-up deadline 60 s, billing task
  interval 15 s, leader lease TTL 300 s with 60 s renewal, and node lease 30 s
  with 10 s renewal.
- **Historical evidence is old and not current-HEAD.** On the representative
  Linux host (Linux `6.8.0-149-generic`, x86_64, 16 logical CPUs, 16 GB,
  PostgreSQL 16.16, loopback) with binary `5ca69721…`, M009 recorded SQLite
  single all-200 at 99.853–314.181 rps; PostgreSQL single about 53–70 rps with
  roughly 5 s pool waits and 500s at 1,024/paced; and multi-instance about
  11.385–37.856 rps with 500/503 degradation, p99 up to 30,030.267 ms, and max
  pool wait about 5,044 ms, while all audits passed and pending work converged
  within about 2.027 s. M020's final binary paced 1,024-client run was all-200 at
  410.361 rps, 1,025 clients produced `200:1024, none:1`, and leader failover took
  299.862 s. No current-HEAD matrix exists at `a04f3576`.
- **Audited bottlenecks owned by M032–M037.** `rust/src/db/domains/coordination.rs`
  serializes shared fairness and raw-body work behind global advisory locks;
  `rust/src/identity.rs` caps hash work at a fixed shared concurrency of 2 with
  a 5 s permit wait and holds permits through blocking Argon2id work;
  `rust/src/billing/delivery.rs`, `billing/payments.rs`, and the fenced
  `billing_delivery` task drain settlement/top-up work sequentially and the
  global-task leader TTL is 300 s; admin/billing reads in
  `server/dashboard/admin.rs`, `server/dashboard/billing.rs`, and
  `server/health.rs` contain N+1 or full-aggregate scans; and
  `db/domains/billing_ledger.rs` / `billing_payments.rs` repeat account/settings/
  bucket lock statements inside one transaction. Exact same-account money
  serialization and the shared global bucket's own token-consumption
  serialization remain legitimate limits.
- **Current-HEAD surfaces unmeasured.** Admin/operator reads, authentication and
  registration throttle/hash behavior, payment/top-up delivery and failover,
  public site pages, and multi-instance soak have no current-HEAD representative
  host evidence. M038 owns that non-shipping qualification; M032–M037 own only
  the bounded production changes named in their plans.

## 5. Target architecture

```text
                     operator-owned LB / TLS
                              |
              +---------------+---------------+  N stateless EggPool nodes
              |               |               |
       +------v------+ +------v------+ +------v------+
       | server      | | server      | | server      |
       | routing /   | | routing /   | | routing /   |
       | coordinator | | coordinator | | coordinator |  <- one shared core
       | wire/billing| | wire/billing| | wire/billing|
       +------+------+ +------+------+ +------+------+
              |               |               |
              |   coordination ports (mode selected)
              |   local in-memory  |  PostgreSQL shared
              |               |               |
              +-------+-------+-------+-------+
                      | typed persistence contract
                      | one logical schema authority
             +--------+--------+
             |                 |
       +-----v-----+     +-----v------+
       | SQLite    |     | PostgreSQL |
       | adapter   |     | adapter    |
       | local /   |     | single /   |
       | single    |     | multi      |
       +-----------+     +------------+
```

- **Shared core.** Eligibility, selector and provider/model routing, coordinator
  execution/finalization/reconciliation, wire codecs, billing calculations,
  authorization, and public surfaces stay one code path. Profiles and cluster
  mode select storage and coordination implementations; they do not fork
  routing semantics.
- **Persistence contract.** Domain modules know typed repository operations, not
  SQL or driver row types. One logical schema manifest is the single schema
  authority; SQLite keeps its immutable v1-v87 history and single-gate adapter,
  and PostgreSQL has a generated baseline plus paired future migrations with a
  schema parity test. Atomic repository commands own budget, ledger, settlement,
  idempotency, and permit semantics so PostgreSQL concurrency is not accidental.
- **Coordination ports.** Single mode keeps today's in-memory limiters/throttles,
  process-local health/quota caches, and no extra database round trips. Multi
  mode shares admission fairness, token/request/member-tier limits, raw-body
  per-principal budget, abuse throttles, capacity permits, health/quota revision
  visibility, node leases, and background-task leadership through PostgreSQL
  using database time and fencing. Strict monetary/authorization state stays
  transactional, never lease-cached.
- **Operator boundary.** The operator supplies the load balancer/TLS, identical
  domain configuration and secrets per node, and PostgreSQL HA/backup/PITR. The
  application does not distribute config files or credentials and refuses
  only member self-service personal-upstream mutation in multi mode. The active
  administrator/operator/CLI may add or remove with
  `require_self_service: false`; the operator keeps those files equivalent on
  every node. Each node keeps the shipped runtime and transport ceiling; the
  fleet is scaled by adding nodes
  until evidence supports a different runtime decision.

## 6. Dependency graph

### Hard dependencies

- ADR-0041 acceptance -> `public-production` M001.
- ADR-0042 acceptance -> `public-production` M002.
- `public-production` M002 -> `public-production` M003.
- `public-production` M003 -> `public-production` M004.
- `public-production` M004 -> `public-production` M005.
- `public-production` M005 -> `public-production` M006.
- `public-production` M006 and ADR-0043 acceptance -> `public-production` M007.
- `public-production` M008 (its Linux paced-stream condition observed through `public-production` M020) -> `public-production` M009.
- `routing-policy-capacity` M003 -> `public-production` M018.
- `public-production` M019 has no hard dependency; it is a functional-only split from `public-production` M009.
- `public-production` M020, M021, M022, and M023 have no hard dependency; they are correctives over closed milestones (M020 over M008/M006/M007, M021 over M006/M007, M022 over M004/M008/M015, and M023 over M006/M007/M013/M014/M018). `public-production` M023 resolves the coordination defect exposed by `public-production` M009 and its final evidence runs on the corrected binary.
- `public-production` M032–M037 have no hard dependency beyond closed M001–M031 and the accepted ADRs; each is a bounded production change over existing owners.
- `public-production` M032–M037 -> `public-production` M038 (hard): the current-HEAD cross-surface qualification measures the corrected implementation after all six production remediation milestones close.

### Interface dependencies

- `public-production` M002 defines the repository operation contract consumed
  by `public-production` M003, `public-production` M004,
  `public-production` M005, and `public-production` M006.
- `public-production` M007 consumes the concurrency-cap semantics owned by
  `routing-policy-capacity` M003 and the membership/limits policy owners; it
  does not edit that closed-scope plan.
- `public-production` M018 consumes the same closed concurrency-cap semantics
  and the PostgreSQL coordination permit and node-lease tables introduced by
  `public-production` M007; it does not edit either closed-scope plan or
  closure.
- `public-production` M008 touches the coordinator, stream, settlement, and
  reconciliation owners whose repository calls move during
  `public-production` M004 and `public-production` M005; it may proceed in
  parallel against the current owners and must be rebased onto the contract.
- `public-production` M009 extends the harnesses of `public-deployment` M008 and
  `deployment-capacity` M009.
- `public-production` M020 extends the M008 supervisor and M006/M007 PostgreSQL
  pool read-only and extends the non-shipping M009 runner/fixtures without
  changing production behavior.
- `public-production` M021 corrects shared read SQL in the M006/M007 backend and
  persistence contract; `public-production` M022 corrects M004/M008/M015 crash
  reconciliation on the same shared persistence contract; `public-production`
  M023 corrects M006/M007/M013/M014/M018 coordination transaction lock ordering
  without changing their interfaces or schema.
- `public-production` M019 extends the non-shipping
  `scripts/qualification_public_scale.py` harness against the shipped M006/M007
  backend and cluster configuration and the closed M018 shared-permit path
  without editing those closed-scope plans or closures.
- `public-production` M010 consumes the nine security-hardening plans and their
  current evidence; `public-production` M011 consumes the payment-boundary
  plan/closure; `public-production` M012 consumed the four implemented
  presentation milestones, which are now closed.
- `public-production` M013 defines the one PostgreSQL URL/TLS validation
  interface consumed by `public-production` M016 and the one synchronous
  database-clock UTC bound helper consumed by `public-production` M015; neither
  plan creates a second owner.
- `public-production` M032 and M036 share one internal hashed keyed-lock and
  narrow namespace-gate helper, with distinct fairness/raw-body and
  authentication/throttle hash namespaces; both plans must keep the helper
  private and preserve sorted/deduplicated lock ordering and live lease checks.
- `public-production` M033, M034, and M035 share the existing task-supervisor and
  fenced `billing_delivery` callback seam: M033 owns bounded concurrent duty
  drain and prompt cancellation/lease-loss behavior, M034 owns the one leader
  TTL/renewal authority and callback renewal/abort, and M035 adds a named
  diagnostic refresh duty without changing delivery semantics. They must be
  rebased if they land in a different order.
- `public-production` M035 only reads ledger/balance-cache state after M037's
  read-side remains unchanged; M037 has no dependency on M035 and can proceed
  independently.
- `public-production` M038 consumes the implemented and closed M032–M037 seams
  read-only; any exposed correctness defect goes to a separate corrective plan,
  not into the evidence milestone.

### Soft dependencies

- `public-production` M008 is soft on `public-production` M006/M007 for
  multi-instance load testing, but its convergence regression is testable on the
  current single-node runtime and must not wait for PostgreSQL.
- `public-production` M010 and `public-production` M011 can proceed in parallel
  with the persistence chain; they touch different acceptance evidence.
- `public-production` M016's architecture/schema-head wording and recorded
  ignored-test inventory are soft on `public-production` M015's v89 manifest
  and `public-production` M013's explicit PostgreSQL test gating; either order
  lands, and M016 records the head and counts it observes.
- `public-production` M032 and M036 may proceed in parallel once the shared
  keyed-lock/namespace-gate helper contract is fixed; M033, M034, and M035 may
  proceed in parallel after rebasing on the task-callback seam; M037 is
  independent; M038 is last.

### Operational dependencies

- `public-production` M009 needed a representative Linux host and a real
  PostgreSQL service; both were supplied for execution, and a virtualized host
  can provide functional evidence only, not the representative-hardware
  serving-envelope gate. `public-production` M020 and M023 also used the
  representative Linux host for their focused reproduction and matrix rerun.
  The local functional-only split `public-production` M019 is closed through
  `plans/closure/public-production/019-status.md` and does not satisfy this
  operational dependency.
- `public-production` M019 needed a disposable local PostgreSQL service for its
  PostgreSQL single-node and two-node startup smokes; it is closed on local
  PostgreSQL 17.12 evidence only and makes no serving-envelope claim.
- `public-production` M010 needs a disposable systemd Linux host for the service
  unit evidence of `security-hardening` M007; without it that milestone cannot
  claim a full closure.
- `public-production` M011's operator qualification procedure requires an
  operator-provided external billing service for the live run; the repository
  work itself is not blocked on it.
- `public-production` M012's implementation commits for its four milestones
  were present on the committed tree, and its closure followed the four closure
  records; closure did not precede a committed tree.
- `public-production` M032–M037 tests run against SQLite and a disposable local
  PostgreSQL service for shared/persistence/concurrency checks; no
  representative host is required for their correctness tests.
- `public-production` M038 requires representative Linux hardware and a real
  PostgreSQL service. A developer/virtualized host, loopback-only SQLite run,
  or functional-only smoke cannot close it; the live operator billing run remains
  a separate external condition.

## 7. Milestones

### Milestone 1 — Retire upstream redistribution attestation

Class: invariant

Objective: remove `redistribution_approved` from startup prerequisites and
routing eligibility, require at least one enabled upstream account, update
documentation/guards/tests to state operator responsibility, tolerate the key
for one release with a bounded notice, and make member personal accounts
eligible under their real gates.

Dependencies: ADR-0041 acceptance (hard).

Deliverable boundary: configuration, deployment prerequisite, eligibility,
console count/filter, reload-policy entry, tests, tooling guard, and docs. No
schema change, no new legal/attestation replacement, and no change to other
account/budget/health gates.

User or operator value: a public operator is not blocked by a boolean the code
cannot verify, existing configurations do not break on upgrade, and member
personal accounts are not silently excluded.

Exit conditions: both public profiles start with an enabled unattested account
and refuse with zero enabled accounts; no `redistribution_unattested` path
remains; personal-account eligibility works under a public profile; the retired
key is inert with one bounded notice during the tolerance release and documented
for rejection next release; all guards and tests pass; ADR-0041's canonical text
amendments are applied on acceptance without rewriting historical records.

Deferred work: the next-release removal of tolerant parsing follows the notice
boundary; any future operator-authored compliance note is not a runtime gate.

### Milestone 2 — Shared persistence contract and schema authority

Class: infrastructure

Objective: define the backend-neutral typed persistence contract, the single
logical schema manifest with parity validation, the backend-capability and
clock/time rules, and the dual-backend behavioral contract test harness, with
SQLite behavior and schema v87 unchanged.

Dependencies: ADR-0042 acceptance (hard).

Deliverable boundary: `rust/src/db/` contract and SQLite adapter boundary,
schema manifest and validator, contract-test fixtures, migration authority
rules, documentation. No domain porting, no PostgreSQL dependency yet, no new
operator config leaf.

User or operator value: future storage work has one owner and one schema truth;
no local behavior changes.

Exit conditions: contract and SQLite adapter wrap existing behavior without
changing tests or the database file; schema manifest matches live SQLite head
and fails on deliberate drift; the contract test harness runs and covers logical
types, constraints, transactions, idempotency, time, generated ids, and
trigger effects; existing migration checksums stay immutable; architecture docs
state the no-raw-SQL rule and concurrency requirements for later ports.

Deferred work: domain porting, PostgreSQL driver/adapter, operator backend
configuration, cluster coordination tables.

### Milestone 3 — Port identity and control-plane persistence

Class: infrastructure

Objective: move identity, sessions, registration, access policy, security
events, operator/control-plane, and lifecycle persistence behind typed
repository operations, removing raw SQL and rusqlite types from those owners
while preserving SQLite behavior.

Dependencies: `public-production` M002 (hard).

Deliverable boundary: the identity/security/control-plane slice of
`rust/src/db/repositories.rs` and the owned modules listed in the plan; typed
operations for credentials, sessions, registration/invitation/recovery tokens,
policy profiles, routing policy, audit/security events, generation/process state,
and operator administration. Existing in-memory throttles are not moved to the
database here; they are given ports in Milestone 7.

User or operator value: no change to auth, console, or CLI behavior; the
persistence contract is proven on high-churn security reads/writes.

Exit conditions: no SQL or rusqlite type remains in the owned modules; all
owned repository operations are typed and tested through the contract; session,
login, registration, invitation, policy, audit, and admin tests are unchanged
and green; migration/schema unchanged; contract tests cover the owned atomic
operations.

Deferred work: money/budget/coordinator persistence (Milestone 4), telemetry/
catalog/health/dashboard reads (Milestone 5), shared throttles (Milestone 7).

### Milestone 4 — Port money, budget, and admission persistence

Class: invariant

Objective: move budget rules/holds/usage, instance budgets, commercial plans,
personal-upstream grants/bindings, billing tariffs/payments/delivery/ledger/
settlement, routing-policy/quota snapshot reads used by admission, and the
coordinator's admission/publication/finalization/reconciliation writes behind
typed atomic repository operations with explicit concurrency semantics.

Dependencies: `public-production` M003 (hard).

Deliverable boundary: the money/admission slice of repositories and the
coordinator/request/billing/budget modules listed in the plan. Each
check-then-act operation becomes one atomic command with named locking/unique-
constraint semantics for PostgreSQL; SQLite continues inside its single gate.

User or operator value: no balance, budget, plan, settlement, or request status
changes on SQLite, while the path is ready for safe PostgreSQL concurrency.

Exit conditions: no raw SQL outside the persistence adapter in the owned
modules; every financial/admission mutation is a typed atomic operation;
idempotency for credit grants, ledger postings, settlement, and top-up delivery
is enforced and tested; double-spend/concurrent-session tests are authored
against the contract (full PostgreSQL execution in Milestone 6); SQLite suite
and migration unchanged; no secret/prompt/body persistence introduced.

Deferred work: actual PostgreSQL concurrency run (Milestone 6), shared quotas/
permits (Milestone 7), qualification under load (Milestone 9).

### Milestone 5 — Port public, telemetry, health, and read-model persistence

Class: infrastructure

Objective: move public-site content, public offering, public statistics/read
models, model-info facts, metrics/retention/integrations/backup calls, task
supervisor persistence, catalog reads/cache/refresh, health repository, runtime
and dashboard read-model SQL behind typed repository operations, preserving all
public outputs, disclosure boundaries, and analytics semantics.

Dependencies: `public-production` M004 (hard).

Deliverable boundary: the telemetry/public/dashboard slice of repositories and
the listed owner modules; dialect-neutral time-window operations replacing
SQLite date expressions in shared paths; SQLite maintenance operations exposed
through backend capability calls.

User or operator value: no public byte, figure, disclosure boundary, route, or
retention outcome changes; read models become backend-neutral.

Exit conditions: no raw SQL outside the adapter in owned modules; public site,
stats, directory/model/comparison, dashboard, catalog, health, retention, and
backup behavior tests remain green; time-window and aggregation contract tests
pass; no caching of prohibited pricing projections or new disclosure; schema/
migration unchanged.

Deferred work: PostgreSQL adapter implementation (Milestone 6), shared health/
quota refresh and task leases (Milestone 7), performance qualification
(Milestone 9).

### Milestone 6 — PostgreSQL backend for single-node public deployments

Class: capability

Objective: implement the PostgreSQL adapter, generated schema baseline, paired
migration/checksum authority, connection pool, backend configuration
(`[database].backend`, named environment URL), no-default typed rejection,
SQLite-only maintenance isolation, and dual-backend contract/concurrency tests
for a single server process.

Dependencies: `public-production` M005 (hard); ADR-0042 acceptance.

Deliverable boundary: PostgreSQL driver/TLS dependencies and feature wiring,
adapter and migrations, config/reload rows, backend-specific maintenance guards,
contract/concurrency tests, CI/test service instructions, and operator
documentation for single-node PostgreSQL.

User or operator value: an operator can run a single-node public instance on
PostgreSQL without changing the routing core; SQLite local deployments are
unchanged.

Exit conditions: fresh PostgreSQL database migrates from empty to head under an
advisory lock with checksum validation; schema parity passes; the full
dual-backend contract and concurrency suite proves budgets/ledger/settlement/
credits cannot double-spend or duplicate; config validation/refusal and no
default build behavior are tested; SQLite-specific backup/checkpoint/restore
paths refuse clearly under PostgreSQL; schema version and pool diagnostics are
secret-free; default and no-default checks, strict Clippy, serial suites, locked
release build, cargo deny, and tooling suite pass. Multi-instance mode is not
part of this milestone.

Deferred work: multi-instance coordination (Milestone 7), scale measurements
(Milestone 9), data import from SQLite.

### Milestone 7 — Multi-instance public serving over PostgreSQL

Class: capability

Objective: add explicit `[cluster].mode = "multi"`, shared implementations for
all deployment-wide admission/abuse/capacity/health/quota coordination ports,
node and leader leases with fencing, singleton background-task ownership,
node-local buffer flushing, and refusal of member self-service personal-upstream
file mutation while operator/admin/CLI provisioning remains available, with one
unchanged routing core and single mode unchanged.

Dependencies: `public-production` M006 and ADR-0043 acceptance (hard).

Deliverable boundary: cluster configuration/reload/validation, coordination
schema tables (PostgreSQL-only if declared in the manifest), shared port
implementations, task classification and leadership, multi-process test
harness, diagnostics, and operator docs. No runtime or ceiling change and no
new coordination service.

User or operator value: a public deployment can add nodes behind its load
balancer while preserving fleet-wide budgets, ledger, limits, caps, sessions,
policies, and background work; local SQLite remains single-node and unchanged.

Exit conditions: multi with SQLite or local/inherit fails startup; multi-process
tests show fleet-wide fairness/token/member/body/throttle limits, capacity
permits, single task leaders with failover/fencing, shared health/quota
visibility, cross-node sessions/admin forms, and strict budget/ledger/settlement
atomicity; member self-service personal-upstream mutation is refused while
administrator/operator/CLI add/remove with `require_self_service: false` remains
available; database outage fails closed without SQLite fallback; node failure
expires leases and reconciles pending state idempotently; single-node
SQLite/PostgreSQL paths stay unchanged and all gates pass.

Deferred work: full scale qualification (Milestone 9), any future runtime/ceiling
decision, HA/backup implementation (operator-owned).

### Milestone 8 — Pending-request convergence at high concurrency

Class: invariant

Objective: reproduce and fix the unresolved ADR-0040 finding in which admitted
requests remain pending with active reservations at high client concurrency,
covering finite and streaming paths, client cancellation/disconnect, upstream
timeout, backpressure, finalization pressure, and database failure/restart;
ensure every admitted request reaches a terminal state or is durably reconciled
without stranded reservations or lost/duplicated settlement.

Dependencies: none hard; interface with the persistence porting chain; soft on
`public-production` M006/M007 for multi-instance load runs.

Deliverable boundary: diagnosis, root-cause fix in the owning coordinator/
stream/finalization/reconciliation modules, deterministic regression tests, and
secret-free bounded diagnostics. No transport ceiling or runtime flavour change;
no budget semantics change; no schema change unless separately justified and
approved.

User or operator value: high-concurrency clients get complete responses and
operators do not accumulate stuck pending rows or permanently held allowances.

Exit conditions: root cause is explained and documented with before/after
evidence; deterministic tests reproduce the failure path on baseline and pass on
the fix using observable fixture boundaries and bounded timeouts (no fixed
sleeps); concurrency 1,024/1,025 scenarios converge or record a bounded
terminal/retry outcome; no request remains pending with an active reservation
after the bounded reconciliation boundary; settlement is idempotent and never
lost or double-debited; full serial suite and tooling pass.

Deferred work: multi-instance qualification under load (Milestone 9); runtime/
ceiling changes only through a separate evidence-gated ADR.

### Milestone 9 — Public-scale serving-envelope qualification on PostgreSQL and multi-instance

Class: infrastructure

Objective: measure and record the public-scale serving envelope of a
declared-public instance on representative Linux hardware with a real PostgreSQL
service, on single-node PostgreSQL and multi-node PostgreSQL deployments:
per-node and fleet throughput, latency, error behavior, database contention and
pool wait, shared-limit and lease overhead, failover behavior, and settlement
correctness at 64, 256, and 1,024 client concurrency per node and aggregate load
across nodes, with finite and paced-stream workloads and explicit failure
scenarios. This milestone owns only the representative-hardware serving-envelope
matrix; local functional-only SQLite/PostgreSQL startup and health qualification
was split into `public-production` M019 and its reports are not capacity
evidence. No production runtime, schema, configuration, protocol, or ceiling
change is made automatically.

Dependencies: `public-production` M008's paced-stream condition (observed
through `public-production` M020); representative Linux hardware and a real
PostgreSQL service (operational, supplied). `public-production` M006, M007,
M018, M019, M020, M021, M022, and M023 are closed. `public-production` M009
executed the 51-cell matrix on the representative Linux host and PostgreSQL
16.16; the raw multi-instance load cells exposed the `public-production` M023
coordination defect, and the final evidence is the rerun on the corrected
binary.

Deliverable boundary: representative-hardware execution of the 51-cell matrix
and evidence index, machine-readable + narrative serving-envelope evidence,
failure/layer and binding-limit analysis, and operator deployment capacity notes.
The non-shipping runner, fixtures, matrix, sanitizer, and local functional
startup path already exist. Any capacity claim remains evidence-scoped;
production runtime/ceilings stay as shipped.

User or operator value: an operator knows the measured per-node and fleet
behavior, the binding limits, failure modes, and prerequisites before promising
public scale, and can distinguish a representative-hardware envelope from local
functional startup evidence.

Exit conditions: `public-production` M008 is fully closed; runs on
representative Linux hardware with a real PostgreSQL service cover SQLite
regression, single-node PostgreSQL, and multi-node PostgreSQL at 64/256/1024
client concurrency per node and aggregate load across nodes, with finite and
open-stream workloads, shared limits/caps enabled, auth/budget/plan/settlement
active, and failure/lease scenarios; evidence shows correctness (no
double-spend/lost settlement, no stranded reservations, one task leader) and
records where throughput/latency/failover behavior degrades; all artifacts are
reproducible from a recorded commit/config and contain no secrets or raw
prompts; no published guarantee exceeds measured evidence; full test/tooling
gates pass. A virtualized/developer host or `public-production` M019
`functional_only` report never satisfies these exit conditions and makes no
serving-envelope claim.

Deferred work: any runtime flavour, transport ceiling, fan-in, or capacity
default change requires a new accepted ADR comparing baseline and candidate
under ADR-0039/ADR-0040; representative hardware qualification of
`public-deployment` M008 can consume the same runner.

### Milestone 10 — Security hardening closure and decision gates

Class: invariant

Objective: verify the implemented security-hardening work
(`security-hardening` M001, `security-hardening` M002,
`security-hardening` M003, `security-hardening` M004,
`security-hardening` M005, `security-hardening` M007, and
`security-hardening` M009) against its acceptance criteria, close what truly
passes with records and registry updates, and record crisp decision inputs for
the still-blocked `security-hardening` M006 (signature authority) and
`security-hardening` M008 (russh advisory) without bypassing either blocker.

Dependencies: none hard; operational systemd host for the service-unit evidence
of `security-hardening` M007.

Deliverable boundary: verification evidence, corrective plans if defects are
found, closure records for passing milestones, and a blocker/decision brief for
M006/M008. No new security feature beyond fixes required to pass an existing
acceptance criterion; no advisory exception removal without an actual fix.

User or operator value: security posture is honestly recorded and not left in
limbo; release decisions have current evidence and explicit remaining blockers.

Exit conditions: every implemented milestone either has a closure record backed
by executed checks or a documented open finding/corrective plan; no milestone is
closed on compilation alone or with an unresolved high/critical finding;
M006/M008 remain blocked or unblock only through an accepted decision/upstream
fix; plans/roadmaps/registry agree; no historical closure is rewritten.

Deferred work: signature-authority implementation after its ADR; russh
resolution after Eggress release, patched vendoring decision, or no-SSH
decision; any new security milestone registered separately.

### Milestone 11 — Payment-boundary qualification evidence

Class: invariant

Objective: close the repository-side evidence gaps recorded by
`public-deployment` M010: add route-level HTTP negative tests for missing or
wrong bearer credentials, oversized body, unknown fields, absent-config route
behavior, and secret non-leak; add a reproducible operator-side qualification
procedure/evidence template for checkout acceptance/expiry, authenticated credit
confirmation plus replay/conflict 409, consented top-up ask/confirmation, and
reconciliation. The external live operator run remains external.

Dependencies: none hard; the real operator-side billing-service run remains the
closure condition of `public-deployment` M010 (operational/external).

Deliverable boundary: route-level tests and any fixes required by them, a
sanitized operator runbook/evidence template, and closure evidence for this
milestone. No processor SDK, payment instrument, new route, new field, or change
to the ADR-0014 settlement contract.

User or operator value: the authenticated grant fence and body/unknown-field
limits are proven over HTTP, and an operator can collect the exact evidence
needed to finish the payment-boundary qualification.

Exit conditions: route-level tests exercise the real router/middleware/body
limit for all listed negative cases and assert category-only errors with no
secret echo; existing payment/ledger/settlement tests stay green; the operator
procedure records exact redacted observations for checkout, credits, replay/
conflict, consent, top-up, and balance/posting snapshots; local verification
passes; this milestone does not claim the external live run occurred.

Deferred work: the real operator service run and the eventual disposition of
`public-deployment` M010 remain outside this plan; no cardholder data or
processor credential enters the repository.

### Milestone 12 — Public presentation milestone closure

Class: polish

Objective: verify and close the already-implemented presentation corrective
milestones `public-deployment` M061, `public-deployment` M062,
`dashboard` M016, and `on-prem-user-access` M025 with proper closure records,
roadmap/plan status updates, and registry updates, without redesign or new
features.

Dependencies: none hard; implementation commits must be present on the branch;
closure order follows their implementation dependencies.

Deliverable boundary: acceptance verification with existing tests/guards and
required rendered/browser evidence, closure records, plan status
`implemented`, roadmap status/table updates, registry recently-closed updates.
No stylesheet, renderer, route, schema, config, or presentation redesign beyond
fixing a defect that blocks an existing acceptance criterion (which should be
registered as corrective work if non-trivial).

User or operator value: the shipped public and console presentation fixes are
recorded as closed with reproducible evidence rather than lingering as
implemented-but-open work.

Exit conditions: each of the four milestones has verified acceptance evidence;
no unresolved high/critical finding or open corrective plan; closure records
and registry updates are consistent; dependent closures respect order; all
focused/tooling/full gates pass as required by each plan; historical records are
not rewritten.

Closure: `plans/closure/public-production/012-status.md` (`closed`).
The four presentation corrective milestones are closed with validated closure
records in dependency order: `public-deployment` M061 at `e32c3c2a`,
`public-deployment` M062 at `643ea116`, `dashboard` M016 at `b4c0eeba`, and
`on-prem-user-access` M025 at `7cfe998c`. Each record passes the shape,
citation, outside-repository, result, severity, unresolved-finding, and
open-corrective-plan checks, and names its dependency closure baseline. The
focused tests, guards, browser measurements, full isolated serial workspace
suite, full tooling suite, release-document validation, and `git diff --check`
pass. No code, stylesheet, renderer, route, query, field, schema, configuration
leaf, migration, dependency, palette, or asset changed in this milestone, and
no historical closure record was rewritten.

Deferred work: future presentation improvements are new milestones, not part of
this closure.

### Milestone 13 — PostgreSQL fail-closed execution and persistence contract corrective

Class: infrastructure

Objective: enforce fail-closed PostgreSQL TLS and URL validation, migrate before
coordination on every server entry path, make PostgreSQL test gating explicit
with required `--ignored` CI selections that exclude subprocess-only helpers,
make operation locking declarations executable with PostgreSQL concurrency
witnesses, and bind one database-clock UTC value explicitly in dashboard and
operator windows.

Dependencies: none hard; M004–M007 are closed and ADR-0042/0043 are accepted.
M013 owns the PostgreSQL URL/TLS validation interface consumed by M016 and the
synchronous UTC database-clock helper consumed by M015.

Deliverable boundary: one validation owner in `db/postgres.rs` used by
`Database::open` and exported for M016's `runtime::check_config` call-site
move; one startup order in `server/mod.rs`; explicit ignored/required
PostgreSQL tests and workflow
helper filters; checked operation-spec consumption and PostgreSQL concurrency
witnesses; one shared UTC helper and explicit half-open bounds in the named
dashboard/operator queries; focused/build/tooling/PostgreSQL evidence and
documentation. No financial settlement, replay, hold-expiry, leadership,
finalization, boundary-guard, changelog, capacity-permit, schema, migration, or
public behavior change.

User or operator value: a TCP PostgreSQL deployment cannot silently fall back to
plaintext, a server cannot begin coordination on an un-migrated schema, an
explicit PostgreSQL test run cannot pass by skipping its gates, a declared
locking contract is exercised by production commands, and one query result does
not straddle two database clock readings.

Exit conditions: TLS/sslmode and secret-free validation tests pass; all three
entry points fail before coordination/listener when migration fails; a missing
PostgreSQL URL fails a selected ignored run and CI runs the selected gates with
exact helper filters; every locking class has a PostgreSQL production-path
witness and spec mismatches roll back; affected windows have no direct
`datetime('now')` and use the one shared helper; focused, full serial, strict
Clippy default/no-default, tooling, and selected PostgreSQL runs pass; docs,
roadmap, registry, and the future closure record agree with no schema change.

Deferred work: M014's leader/finalization/self-service corrective, M015's
financial atomicity/replay/hold-expiry migration, M016's boundary-guard/
`check_config`/documentation/ignored-count/changelog corrective, M017's
capacity-permit wiring, and M009's representative-hardware qualification stay
outside this milestone.

### Milestone 14 — Multi-instance leadership, upstream boundary, and convergence corrective

Class: invariant

Objective: correct the personal-upstream refusal wording to member self-service
only while proving operator/admin/CLI provisioning remains available; pass the
leader epoch/fence into global task callbacks and verify it atomically with
durable effects; make finalization handoff supervisor-owned with one pending
count and truthful reconciliation; and prove observable convergence without
rewriting M007/M008 history.

Dependencies: none hard; M007 is closed and M008 is conditionally closed through
their historical records; ADR-0010/0042/0043 are accepted. M007 and M008 closure
records stay immutable and M008's Linux condition remains the named condition.

Deliverable boundary: active roadmap/architecture wording and admin/CLI/member
regression tests; task callback authority carrying leader epoch/fence and
atomic fenced-effect checks; supervisor-captured runtime/retained handoff used
by finite and streaming finalization drops; one consistent pending-registration
state/count; real `reconcile_once` behavior or explicit unsettled result;
observable startup `CrashReconciler` convergence evidence; no schema,
migration, public shape, runtime/ceiling, or financial behavior change.

User or operator value: an operator still provisions personal upstreams across
nodes while member self-service mutation is refused; a node that lost leadership
cannot commit a stale durable task effect; and a live supervisor does not lose a
finalization command because the dropping caller lacks a runtime context.

Exit conditions: active wording and tests agree on member-only refusal and
operator provisioning; a two-node PostgreSQL lease-loss-during-callback test
shows the stale node commits nothing and the new leader once; finite/stream
handoff, capacity-wait, drain, counter-transition, and runtime-shutdown/restart
reconciliation tests pass with observable barriers; baseline-failing evidence is
recorded; focused/full serial/tooling/strict Clippy/no-default tests pass;
docs, roadmap, registry, and the future closure record agree; M008 remains
conditional and M009 blocked.

Deferred work: M008's Linux 1,024/1,025 reproduction and M009's
representative-hardware qualification; M013's validation/startup/test-gating/
locking/UTC work, M015's financial migration, M016's boundary/docs/changelog
work, and M017's capacity permits stay outside this milestone.

### Milestone 15 — Financial atomicity, replay-key scope, and hold-expiry corrective

Class: invariant

Objective: settle only one active, unexpired reservation split with an atomic
state transition and rollback on conflict; scope ledger and plan-grant replay
keys/lookups by account and purpose; exclude expired holds from every active
budget/concurrency calculation using one explicit database UTC bound; and add one
paired SQLite/PostgreSQL migration for the replay indexes.

Dependencies: none hard; M004/M006 are closed and ADR-0014/0015/0042/0043 are
accepted. M015 consumes M013's synchronous UTC helper and observes the paired
migration authority. M016 is soft on the resulting v89 schema head.

Deliverable boundary: guarded `settle_usage` and concurrent settle/release
behavior; account-scoped ledger/plan replay lookups and tests; SQLite
`0089_payment_replay_account_scope.sql` and generated PostgreSQL
`090_payment_replay_account_scope.sql`; schema manifest v89, checksums,
generator, parity/inventory expectations, and focused/PostgreSQL evidence;
active-hold expiry predicates in user/instance budgets and ledger; payment and
database documentation. No public payment API, site figure, settlement policy,
provider transport, capacity permit, schema history rewrite, or historical
closure change.

User or operator value: a released or expired hold cannot post a charge, two
accounts reusing one operator reference cannot collide or replay each other's
grant, an expired reservation does not occupy a member or instance budget, and
SQLite/PostgreSQL migrations stay paired and auditable.

Exit conditions: active settlement math/shortfall/prepaid floor remain unchanged
and released/expired splits produce no posting/state change; conflict rolls
back all postings; cross-account and cross-purpose replay tests pass on SQLite
and PostgreSQL; active-hold sums exclude expired reservations using one shared
UTC bound; the new migrations, manifest v89, checksums, generator, parity, and
inventory checks pass with `0075`/`0076`/`087`/`088`/`089` immutable; focused,
full serial, strict Clippy default/no-default, tooling, and selected PostgreSQL
runs pass; docs, roadmap, registry, and the future closure record agree.

Deferred work: M013's validation/startup/test-gating work, M014's leadership/
finalization/self-service work, M016's boundary/docs/ignored-count/changelog
work, M017's capacity permits, and M009's representative-hardware qualification
stay outside this milestone.

### Milestone 16 — Persistence boundary, closure evidence, and changelog corrective

Class: infrastructure

Objective: harden the persistence-boundary scanner against raw, multiline,
concatenated, `concat!`, `format!`, and string-added SQL and against
`tokio_postgres` use; move `runtime.rs::check_config` PostgreSQL parsing behind
the `db/` validation owner; correct architecture wording so production
`sql::Connection` closures and the typed contract/catalog/test suite are
distinguished truthfully; record M012's ignored-count mismatch in a new closure
record; and correct only the `[Unreleased]` M001 changelog bullet.

Dependencies: none hard; M001–M006 and M012 are closed, ADR-0038/0041/0042 are
accepted, and the boundary allowance is empty. M016 consumes M013's PostgreSQL
validation interface and is soft on M015's v89 schema head and M013's ignored
test inventory.

Deliverable boundary: hardened `test_persistence_boundary.py` and negative
self-tests; `runtime.rs::check_config` call-site refactor; architecture
documentation correction; future `016-status.md` corrective closure record;
M001 `[Unreleased]` changelog bullet; focused/full serial/tooling/release-doc
evidence. No historical closure rewrite, no test suppression/removal, no schema
or migration change, no production domain SQL refactor, and no M013–M015/M017
implementation.

User or operator value: the persistence boundary cannot be evaded by formatting
SQL or naming the PostgreSQL driver differently, `check-config` and startup use
one secret-free validation owner, readers can distinguish the actual production
boundary from the typed contract, and closure evidence states real ignored
counts rather than an inaccurate zero.

Exit conditions: scanner negative tests reject every new spelling and real scan
stays empty; `check_config` uses the `db/` owner with no driver import and
matches startup; architecture text states both layers truthfully; M012's closure
is byte-identical and the new record reports actual default versus explicit
PostgreSQL counts/known manual tests; only the M001 `[Unreleased]` changelog
bullet changes; focused, full serial, strict Clippy default/no-default, tooling,
closure-citation, and release-doc checks pass; no schema/migration/route/config/
dependency change.

Deferred work: production domain SQL refactoring or a typed-contract wrapper is
not authorized; M013's validation/startup/test-gating, M014's leadership/
finalization, M015's financial migration, M017's capacity permits, and M009's
representative-hardware qualification stay outside this milestone.

### Milestone 17 — Capacity-permit production wiring corrective

Class: infrastructure

Objective: historical; superseded by `public-production` M018. The original
scope was to wire `routing-policy-capacity` M003's provider, provider-model,
and account caps into the production admission path with fenced lease-backed
permits, bounded expiry cleanup, and two-node PostgreSQL evidence.

Dependencies: `routing-policy-capacity` M003 is implemented and closed at
implementation `019af6377a86a9c3e35019e226db52510bb5c3b9` and closure
`plans/closure/routing-policy-capacity/003-status.md`. That closed interface
is process-owned and in-memory with no shared PostgreSQL permit, node-lease
epoch/fence, shared queue, or shared expiry/cleanup. M017 was blocked by its
stop condition because that closed interface differed from its planned shared
contract. It is now superseded by `public-production` M018, which reuses the
existing v88 coordination permit and node-lease tables and does not require a
schema migration; no code or test from this plan is implemented.

Deliverable boundary: remove the dead-code capacity seam and connect it to the
existing production admission/submission path; verify permit renew/release with
node lease epoch/fence and database time; join node leases in active permit
usage; bound cleanup; add two-node PostgreSQL production-path contention, kill,
lease-expiry, stale-release, renewal, DB-outage, cancellation, and single-mode
tests; update deployment/architecture docs and the future closure record. No new
cap vocabulary, overflow queue, routing selection, coordination service,
runtime/ceiling, financial behavior, or schema change.

User or operator value: a fleet cannot multiply a provider/account concurrency
cap across nodes, a killed node's permits stop occupying the cap after bounded
lease expiry/cleanup, and a stale node cannot free another node's permit.

Exit conditions: `routing-policy-capacity` M003 is closed and its cap
interface is consumed without a second vocabulary; the dead-code seam is gone and production admitted requests
acquire/release/renew permits while queued/denied requests hold none; stale
renew/release changes zero rows and active usage excludes expired/lease-lost
permits; cleanup is bounded; a two-node PostgreSQL production-path test proves
contention, kill/expiry, late stale-node non-effect, renewal, and single-mode/
DB-outage behavior with observable barriers; focused/full serial/strict Clippy/
no-default/tooling/selected PostgreSQL tests pass; docs, roadmap, registry, and
closure agree; M007's closure is unchanged and M009 stays blocked.

Deferred work: `routing-policy-capacity` M003 cap policy/overflow/routing
selection, a schema migration if needed (must be separately registered under
ADR-0042), M009 representative-hardware qualification, and M013–M016 correctives
stay outside this milestone.

### Milestone 18 — Shared lease-backed capacity permits

Class: capability

Objective: implement and wire shared, lease-backed provider, provider-model,
and account concurrency permits over the existing PostgreSQL v88
`coordination_capacity_permits` and `coordination_leases` tables, consuming
`routing-policy-capacity` M003's closed cap vocabulary read-only. Single mode
and SQLite keep the process-owned `CapacityRegistry`; multi mode enforces the
same caps across nodes, fences renew/release with the node-lease epoch, bounds
expiry cleanup, and fails closed on database or lease loss.

Dependencies: hard: `routing-policy-capacity` M003 is implemented and closed
through `plans/closure/routing-policy-capacity/003-status.md` at implementation
`019af6377a86a9c3e35019e226db52510bb5c3b9`; its closed contract owns the cap
kinds, key construction, integer limits, queue depth, wait budget, and
overflow/reselect vocabulary. No new hard dependency. Operational: a disposable
local PostgreSQL service for the two-node evidence. Advisory: none.

Deliverable boundary: remove the dead-code shared permit seam and give it a
production caller in the multi-mode admission path; atomically acquire, renew,
and release each candidate's applicable `routing-policy-capacity` M003 permit set
with node epoch/fence and database-time expiry; join active usage to the node
lease; bound cleanup with a scalar count; preserve single-mode process-owned
caps, `routing-policy-capacity` M003's queue/wait/overflow behavior, and the
existing hard-quota reservation; add direct PostgreSQL and two-node
production-path tests, docs, and a future closure record. No schema,
migration, cap kind, queue, refusal/body, configuration leaf, route,
runtime/ceiling, financial, or coordination-service change.

User or operator value: a fleet cannot multiply a provider, provider-model, or
account concurrency cap across nodes; a killed node's permits stop occupying
the cap after bounded lease expiry; a stale node cannot renew or free another
node's permit; and multi-mode database or lease loss fails closed instead of
falling back to node-local capacity state.

Exit conditions: the shared seam is production-reachable and the dead-code
allowances are removed; one short transaction enforces all applicable keys in
canonical order and inserts all or none; active usage joins the current node
lease; renew/release verify the node epoch and stale operations change zero
rows; cleanup is bounded and returns a scalar count; two-node PostgreSQL
production-path tests prove contention, kill/lease expiry, renewal, stale
operations, DB-outage fail-closed, and single-mode behavior with observable
barriers; docs, `AGENTS.md`, roadmap, registry, and closure agree; no schema,
migration, runtime/ceiling, M007 closure, or M009 claim changes.

Deferred work: `routing-policy-capacity` M003 cap policy, limits, queue, or
overflow changes; any member-profile cap not in `routing-policy-capacity`
M003's closed vocabulary; a shared fleet-wide queue; M009 representative-
hardware qualification; M013–M016 correctives; security-hardening decisions;
financial/settlement changes; and historical closure rewrites stay outside this
milestone.

### Milestone 19 — Functional public-scale qualification on local PostgreSQL and SQLite

Class: infrastructure

Objective: split the locally closable functional qualification out of
`public-production` M009. Extend the non-shipping
`scripts/qualification_public_scale.py --functional-only` path to render every
node's config with unique loopback ports, validate all configs through the
shipped parser, run the SQLite single-node HTTP health smoke, and — only when
`EGGPOOL_QUALIFICATION_DATABASE_URL` supplies a disposable local PostgreSQL
database — start the released binary for single-node PostgreSQL or a two-node
multi-mode PostgreSQL deployment, observe bounded health, and reap every child.
Retain sanitized reports labelled `evidence_class: functional_only` and
`qualification_evidence: false`.

Dependencies: none hard. Interface: consumes the shipped `public-production`
M006 PostgreSQL backend, `public-production` M007 multi-instance cluster
configuration, and `public-production` M018 shared-permit path read-only, and
extends the existing qualification runner/fixtures without changing them.
Operational: a disposable local PostgreSQL service for the PostgreSQL smoke;
local PostgreSQL 17.12 was used for the retained evidence. No dependency on
`public-production` M008 closure for a bounded startup health check; the M008
condition is recorded and not claimed closed.

Deliverable boundary: multi-node functional config rendering and per-node
environment, supplied local database URL handling for PostgreSQL topologies
only, bounded sequential startup/health/reaping, focused tooling tests, three
sanitized functional-only reports plus evidence index, and the planning split
(plan, closure, narrowed M009 plan, roadmap, registry, deployment docs, citation
guard). No production runtime, schema, migration, configuration leaf, protocol,
route, status, dependency, or ceiling change; no change to
`scripts/qualification_sbc.py` or the 51-cell matrix vocabulary.

User or operator value: a local operator or developer can verify that the
shipped binary parses each node's public-posture configuration and reaches a
healthy HTTP/database boundary on SQLite or local disposable PostgreSQL without
turning a functional smoke into a capacity claim.

Exit conditions: every node config is validated; SQLite single health passes;
PostgreSQL single and two-node multi health pass only when a disposable local
database URL is supplied, otherwise PostgreSQL remains parser-only and blocked;
all children are reaped and no DSN or secret appears in artifacts; all 51 matrix
cells stay `not_run` with `functional_only_is_not_qualification`; focused/full
tooling, ruff, pyright, release-doc, and diff gates pass; plan, closure,
roadmap, registry, and docs agree; `public-production` M009 stays blocked and
`public-production` M008's condition remains recorded.

Deferred work: load, capacity, latency, throughput, failover, lease,
reconciliation, and settlement audits (owned by `public-production` M009 and
requiring representative Linux hardware and a real PostgreSQL service); closing
`public-production` M008's Linux paced-stream condition; hosted CI execution;
any production runtime/schema/configuration/ceiling change; and any change to
`scripts/qualification_sbc.py` or the physical-SBC refusal stay outside this
milestone.

### Milestone 20 — Finalization-supervisor and PostgreSQL pool diagnostics corrective

Class: infrastructure

Objective: correct the missing additive diagnostics the representative-hardware
qualification depends on and observe the remaining M008 Linux paced-stream
condition. Expose the existing supervisor snapshot as a bounded scalar
`finalization_supervisor` object on `/api/stats/runtime`, expose bounded
PostgreSQL pool capacity and wait counters as a top-level `database_pool`
object with null behavior for SQLite or a build without the backend feature,
and extend the non-shipping `scripts/qualification_public_scale.py` with the
paced-stream 1,024/1,025 reproduction mode and matrix execution scaffolding.
Run the reproduction on representative Linux hardware with the shipped release
binary and retain the sanitized report.

Dependencies: none hard. Interface: consumes the closed M008 finalization
supervisor and the closed M006/M007 PostgreSQL pool read-only, and extends the
non-shipping qualification runner/fixtures without changing production behavior.
Operational: representative Linux hardware for the reproduction; the focused
mode records the PostgreSQL service probe as `not_measured` and exercises the
SQLite single-node topology only.

Deliverable boundary: additive scalar diagnostics and process-local pool wait
observations, runner reproduction/matrix scaffolding with fixture prerequisites,
a sanitized representative Linux report and evidence index, documentation, and
planning/closure records. No runtime flavour, transport ceiling, admission
default, finalization capacity, PostgreSQL pool default, schema, migration,
configuration leaf, protocol, route, public status, dependency, or
`scripts/qualification_sbc.py` change; no full serving-envelope claim.

User or operator value: an operator can inspect finalization capacity and pool
wait behavior from bounded scalar diagnostics without raw failure text, and the
M008 Linux paced-stream condition is observed from executed evidence instead of
inferred.

Exit conditions: `/api/stats/runtime` exposes both bounded scalar objects with
documented null behavior and no auth change; the Linux reproduction captures
`capacity_waits` and `abandoned_registrations`, observes zero pending requests,
zero active reservations, and zero active splits after the bounded window at
1,024 and 1,025, and records the exact status counts including any transport
error; focused/full gates pass; the M008 roadmap row closes through M020 while
its closure record stays conditionally closed and immutable; no ceiling change.

Deferred work: the full 51-cell SQLite/PostgreSQL single/multi serving-envelope
matrix under M009; any runtime or transport-ceiling decision under a separate
accepted ADR; hosted CI execution.

### Milestone 21 — PostgreSQL shared-SQL read-path compatibility corrective

Class: invariant

Objective: correct the shared domain read SQL that PostgreSQL rejects while
SQLite accepts so one shared persistence implementation executes on both
backends: replace bare boolean aggregates with conditional sums and give
nullable filter parameters explicit text casts without changing query results.
Add executable SQLite and PostgreSQL read-path regression coverage, a static
guard against reintroducing either dialect defect, and CI/gating registration;
update the architecture, deployment guide, and agent persistence guidance.

Dependencies: none hard. Interface: corrective over the closed M006/M007
PostgreSQL backend and shared persistence contract; consumes the closed M008/M020
reproduction observation and the available representative Linux host and real
PostgreSQL service for verification. It does not reopen M006/M007 closures.

Deliverable boundary: portable shared read SQL in the affected DB domain modules
and SQLite-only test query, a new `postgres_read_compatibility` regression
target with a disposable-schema PostgreSQL worker subprocess, a Python static
portability guard with negative tests, gating/CI registration, documentation,
and planning/closure records. No schema, migration, manifest, configuration
leaf, protocol, route, public status, dependency, runtime flavour, transport
ceiling, or domain-semantics change.

User or operator value: public and console read paths that previously failed on
PostgreSQL — billing delivery counts, observability statistics, exports,
personal-upstream bindings, model/ping/operator filter queries — execute on
PostgreSQL as they do on SQLite.

Exit conditions: affected reads execute on both backends with matching results;
the SQLite test runs in the serial suite and the PostgreSQL target passes
against local and representative-host PostgreSQL; the static guard rejects both
reintroduced forms; the new gating/CI target is explicit; full gates pass; no
historical closure or accepted ADR is rewritten.

Deferred work: PostgreSQL/multi-instance performance and serving-envelope
measurement (M009); index, query-plan, schema, and capacity changes require a
separate evidence-backed scope.

### Milestone 22 — Crash reconciliation billing split release corrective

Class: invariant

Objective: close the crash-recovery gap exposed by the M009 `node_kill` matrix
cell where startup reconciliation interrupted requests and released reservations
and budget holds but left their `billing_reservation_splits` rows active.
Classify pending and already-interrupted requests holding an active split and
release up to the batch limit active splits belonging to interrupted requests in
the same reconciliation transaction on SQLite and PostgreSQL, recording
`released_at` without posting a ledger entry, moving a balance, folding usage,
or granting credit.

Dependencies: none hard. Interface: corrective over the closed M004/M008/M015
reconciliation, settlement, and ledger owners; the M009 matrix node-kill cell
supplies the defect evidence, and representative Linux hardware plus real
PostgreSQL supply verification. It does not reopen M004/M008/M015 closures and
keeps M021 limited to shared-SQL read-path portability.

Deliverable boundary: bounded classification and active-split release in the
existing reconciliation transaction, additive report/startup counts with an
unchanged persisted event JSON, SQLite crash/leftover/batch tests, a PostgreSQL
concurrency split-release case, startup recovery aggregation test, docs, and
planning/closure records. No schema, migration, configuration leaf, protocol,
route, public status, runtime, ceiling, financial semantics, or new settlement
policy change.

User or operator value: a killed public node converges with zero stranded active
billing splits while preserving settlement evidence and balances.

Exit conditions: active splits on interrupted requests release in bounded passes
on both backends with no money movement and idempotent convergence; a leftover
split on an already-interrupted request releases on the next pass; pending
requests are not released in the same pass; report/startup counts are additive
and event JSON is unchanged; SQLite and PostgreSQL regression tests pass;
representative-host node-kill cells pass with zero active splits; full gates
pass; historical closures stay immutable.

Deferred work: any serving-envelope capacity/performance claim (M009); any
settlement/expiry policy change beyond startup crash reconciliation requires a
separate evidence-backed plan.

### Milestone 23 — PostgreSQL shared-coordination lock ordering and concurrency corrective

Class: invariant

Objective: correct the PostgreSQL shared-coordination transaction path so
concurrent multi-instance requests do not fix a serializable snapshot before an
advisory-lock wait and exhaust bounded serialization replay attempts, returning
`503` or internal storage failures as `public-production` M009 exposed. Acquire
each operation's sorted, deduplicated advisory lock keys at session level before
`BEGIN`, preserve `SERIALIZABLE` isolation and the existing in-transaction
locks as reentrant defense, release in reverse order on every exit, and discard
the pooled lease on any partial-acquire or unlock failure.

Dependencies: none hard. Interface: corrective over the closed
`public-production` M006, M007, M013, M014, and M018 coordination and
persistence owners; the first representative M009 matrix supplies the defect
evidence, and representative Linux hardware with real PostgreSQL supplies
verification. It does not reopen those closures and keeps M021/M022 scopes
unchanged.

Deliverable boundary: session-lock-before-snapshot coordination transaction
handling in `rust/src/db/connection.rs`, centralized lock keys and per-operation
lock sets in `rust/src/db/domains/coordination.rs`, a focused concurrent
PostgreSQL regression test covering authentication, fairness, raw-body,
capacity, quota, leader, cleanup, lock inventory, and cancellation, docs, and
planning/closure records. No schema, migration, checksum, configuration leaf,
protocol, route, public status, dependency, runtime, transport ceiling,
financial, or coordination-service change.

User or operator value: multi-instance public requests under concurrent load no
longer fail authentication and admission with spurious `503` responses from
snapshot-before-lock serialization retries.

Exit conditions: the focused baseline-failing concurrency test passes across
all covered phases with zero residual advisory locks; existing coordination,
concurrency, SQLite, tooling, and full gates pass; the corrected binary reruns
the M020 reproduction and all 51 M009 matrix cells on representative Linux
hardware; residual degradation and binding limits are recorded truthfully; no
schema, config, route, ceiling, financial, or historical closure change.

Deferred work: any redesign of shared coordination throughput, pool sizing, or
capacity envelope; any further production change requires evidence-backed scope
or a separate accepted ADR under ADR-0039/ADR-0040.

### Milestone 24 — PostgreSQL pool coherence and qualification-evidence corrective

Class: invariant

Objective: close the actionable findings from independent review of the staged
M009/M020–M023 work without rewriting historical closures: enforce the
PostgreSQL pool capacity invariant and one coherent diagnostics snapshot, add
the missing node pre-lock to capacity permit acquisition, preserve per-node
status/category counts in qualification sanitization, reject incoherent pool
snapshots in runtime diagnostics validation, append a truth-preserving M009
evidence erratum, and correct the stale token-rate publication metadata with a
concurrent PostgreSQL regression test.

Dependencies: none hard. Interface: corrective over closed M006, M007, M018,
M020, M023, and M009 owners. It does not reopen those closures, does not change
M021/M022 scope, and does not change runtime, ceilings, or the qualification
runner's historical outputs.

Deliverable boundary: `PostgresPool` state coherence and coherent
`PostgresPoolDiagnostics`, the node key in capacity session pre-locks,
sanitizer depth 8 with per-node metrics regression, runtime pool-snapshot
validation, the M009 README erratum, corrected publication spec text plus a
concurrent READ COMMITTED token-rate test, focused/full verification, docs, and
planning/closure records. No schema, migration, configuration leaf, protocol,
route, runtime, transport ceiling, dependency, or financial change.

User or operator value: pool saturation and admission evidence become truthful
and bounded; operator diagnostics cannot report more live connections than the
pool capacity and retained evidence no longer silently hides per-node counts.

Exit conditions: pool invariant holds under concurrent acquire/drop/discard/
close; capacity pre-lock matches transaction work; sanitizer retains documented
per-node counts within its depth bound; validation rejects malformed/incoherent
pool snapshots; README erratum records all named caveats while historical JSON
and closures stay unchanged; concurrent token-rate publication test and all
gates pass.

Deferred work: shared-coordination hot-path optimization (M025); overload
response mapping and operator scaling guidance (M026); any full matrix rerun.

### Milestone 25 — PostgreSQL coordination hot-path scaling improvement

Class: infrastructure

Objective: reduce PostgreSQL shared-coordination cost per public request by
reusing prepared statements per physical pool connection, deferring
`eggpool_lastval()` until identity is read, replacing per-request exclusive
node-lease writes with read-only active-lease verification under shared node
advisory locks with renewal as sole writer, and replacing per-request global
expiry cleanup with active-row filters plus the existing bounded background
prune.

Dependencies: hard on M024's pool-state invariant. Interface: extends the
closed M006/M007/M018/M023 coordination, pool, lease, and session-lock owners;
Gates 1,024 ceilings and Tokio `current_thread` remain ADR-0039/ADR-0040 facts.

Deliverable boundary: per-slot bounded statement cache, lazy fallible
`last_insert_rowid` retrieval, typed shared/exclusive session lock keys and
normalization, renewal-only node lease writes with read-only hot-path lease
verification, expiry-filtered coordination reads with `prune_expired`
retention, focused disposable-PostgreSQL lifecycle/concurrency tests, docs, and
planning/closure records. No schema, migration, index, configuration leaf,
protocol, route, runtime, transport ceiling, dependency, capacity vocabulary,
or financial change.

User or operator value: lower per-request round trips, writes, and node
serialization on the shared PostgreSQL path while preserving exact shared
limits and fail-closed fencing; operators get a documented fail-closed renewal
window rather than accidental per-request lease extension.

Exit conditions: prepared cache is bounded and slot-scoped; lazy identity is
fallible and preserves insert semantics; hot operations verify live leases
read-only under shared node locks while renewal stays exclusive/sole-writer;
expired rows never count as active and bounded prune reclaims them; focused
PostgreSQL tests and all gates pass with zero residual advisory locks and no
capacity claim.

Deferred work: transport/runtime/provider fan-in changes, shared capacity
queue, new schema/indexes, HTTP overload mapping and broad operator guidance
(M026), and any new capacity qualification matrix.

### Milestone 26 — Overload BackendBusy mapping and operator scaling guidance

Class: infrastructure

Objective: map `DatabaseError::BackendBusy` during publication and finalization
to HTTP 503 with a bounded `Retry-After` and a stable secret-free client code,
while keeping generic database/internal failures as 500, and consolidate
measured public-serving ceilings, pool sizing, overload retry semantics,
multi-instance topology, provider fan-in, finalization capacity, raw-body, and
fairness/admission boundaries into operator guidance without changing runtime
or transport ceilings.

Dependencies: hard on M024 for coherent pool diagnostics; interface on M025 for
documented renewal/lease-loss behavior. Interface: consumes closed M006/M009/
M020 persistence and runtime diagnostics owners and the existing endpoint error
surface.

Deliverable boundary: typed `EndpointError::BackendBusy`, narrow
publication/finalization mapping from `DatabaseError::BackendBusy`, stable
`service_busy` body code, `Retry-After: 5` header through one server response
helper, endpoint/middleware tests, consolidated deployment/architecture
guidance, concise AGENTS convention if needed, and planning/closure records. No
schema, migration, configuration leaf, dependency, route, runtime, transport
ceiling, provider, SQLite gate, or new retry engine change.

User or operator value: pool saturation is distinguishable from a defect for
clients and operators, retry advice is explicit, and the published scaling
boundaries match retained measured facts rather than implying a zero-error
capacity SLA.

Exit conditions: only `BackendBusy` maps to the overload 503/body/header path
with no database detail; generic database/internal failures keep 500 and no
retry header; existing 429/503 and request-id behavior is unchanged; docs state
all named boundaries and no capacity guarantee; all gates pass; historical
closures, evidence JSON, and `scripts/qualification_sbc.py` remain unchanged.

Deferred work: any transport-ceiling, runtime-flavour, provider-fan-in, SQLite
gate, or shared capacity queue change; any new qualification matrix run.

### Milestone 27 — Persistence, qualification, and guard corrective (cycle 1)

Class: infrastructure

Objective: close the eleven evidence-backed defects found in the first
post-M026 bug-hunt cycle: restore backend-accurate SQLite busy classification,
make the finalization drain wait for retained work to reach quiescence before reporting a recorded failure while preserving the R004 failed-generation-resident close contract, make qualification sanitization and
report validation lossless and publication-safe, make PostgreSQL qualification
and guard tooling fail closed and honest, and close the reconciliation
active-split convergence gap.

Dependencies: hard on M026; corrective over the M020–M026 persistence,
finalization, qualification, and guard surfaces. No new dependency.

Deliverable boundary: backend-aware SQL row error mapping with a real SQLite
busy regression; quiescence-before-failure-report finalization drain preserving the failed-generation-resident close;
metric-aware, prose-redacting, collision-safe qualification sanitization; raw
report validation and unique cell-ID enforcement; `psql` timeout conversion;
single-count active-reservation auditing; required live-lease waits at every
scenario call site; complete PostgreSQL portability and gating guards; and the
reconciliation active-split exclusion, with focused regressions and planning
records. No schema, migration, configuration leaf, route, protocol, runtime,
transport ceiling, provider, capacity claim, historical closure/evidence, or
`scripts/qualification_sbc.py` change.

User or operator value: SQLite lock contention stays a local busy class rather
than an overload signal, a finalization drain waits for retained work to settle before reporting a recorded failure while the failed generation stays resident for isolation,
qualification artifacts retain token metrics without leaking secrets or
colliding keys, invalid or timed-out qualification runs are recorded honestly,
and static guards fail closed on newly missed PostgreSQL forms and gated tests.

Exit conditions: all eleven findings F01–F11 have passing path-level
regressions; backend busy classification, finalization drain quiescence and failure reporting with the R004 close contract preserved,
qualification sanitization/validation/failure accounting, PostgreSQL guard
coverage, and reconciliation selection are verified; full default and
no-default gates, serial Rust tests, Ruff, Pyright, tooling pytest,
release-doc validation, and `git diff --check` pass; planning records and
citation guard are registered.

Deferred work: any schema/index migration, runtime/transport-ceiling change,
provider fan-in, shared capacity queue, capacity qualification rerun, or new
HTTP status/route/protocol.

### Milestone 28 — Shared fairness, PostgreSQL contention, and lifecycle corrective (cycle 2)

Class: infrastructure

Objective: close the nine evidence-backed defects found in the second
post-M027 bug-hunt cycle: make shared multi-mode fairness certification
non-consuming and faithful to the local conservative refusal semantics, make
concurrent duplicate publication on PostgreSQL return the idempotent result
instead of HTTP 500, bound PostgreSQL advisory-lock waits so stalled holders
cannot park pooled connections indefinitely while preserving wait
observability and migration semantics, close the wrapped finalization
busy-mapping gap in both endpoint error mappers, make the generation
factory's wire-preference swap panic- and cancellation-safe, capture the
Tokio runtime handle for leader/raw-body/quota guard releases, execute crash
reconciliation classification as one declared snapshot read, reject
zero-capacity PostgreSQL pools at the database layer, and classify
PostgreSQL lock-timeout and cancellation SQLSTATEs as the bounded busy class.

Dependencies: hard on M027; corrective over the M018–M027 shared-coordination,
publication, finalization, generation-factory, and persistence surfaces. No
new dependency.

Deliverable boundary: non-consuming snapshot-read shared fairness
certification with a pure conservative decision helper and middleware wiring;
bounded unique-conflict retry in the publication transaction; a five-second
session lock timeout at PostgreSQL connection creation with the migration
advisory lock temporarily unbounded and 55P03/57014 classified as busy; the
wrapped finalization busy arm in both endpoint mappers; an RAII generation
wire-preference guard; captured runtime handles for leader, raw-body, and
quota guards; snapshot-read reconciliation classification; zero-capacity pool
rejection; documentation of the bounded lock wait; focused regressions; and
planning records. No schema, migration, configuration leaf, route, protocol,
runtime, transport ceiling, provider, capacity claim, historical
closure/evidence, or `scripts/qualification_sbc.py` change.

User or operator value: shared multi-instance fairness stops double-charging
the global budget and polluting the legacy principal bucket, concurrent
duplicate publication stays idempotent instead of returning 500, a stalled
PostgreSQL lock holder fails closed within a bounded wait instead of draining
the pool, wrapped finalization overload maps to the documented busy response,
a cancelled or panicking generation candidate cannot leak wire preferences,
off-runtime guard drops release shared state, reconciliation classifies from
one snapshot, a misconfigured zero-capacity pool is reported as configuration,
and lock-timeout/cancellation errors take the bounded busy class.

Exit conditions: all nine findings F12–F20 have passing path-level
regressions; fairness certification, concurrent publication, bounded lock
waits and busy classification, endpoint mapping, wire-preference rollback,
guard release, snapshot classification, and pool validation are verified;
full default and no-default gates, serial Rust tests, Ruff, Pyright, tooling
pytest, release-doc validation, and `git diff --check` pass; planning records
and citation guard are registered.

Deferred work: any schema/index migration, runtime/transport-ceiling change,
provider fan-in, shared capacity queue, capacity qualification rerun, or new
HTTP status/route/protocol.

### Milestone 29 — Coordinator cancellation, billing ledger, and public-surface corrective (cycle 3)

Class: infrastructure

Objective: close the eight evidence-backed defects found in the third
post-M028 bug-hunt cycle: keep a published attempt's claim, reservation, and
durable rows converging when the coordinator future is dropped after durable
publication, settle an active reservation split even after its admission TTL
passed, count only completed/success statuses as public rollup successes, fold
every rendered directory field and operator asset digest into the public page
validators, include in-period plan adjustments in expiry accounting, replay
frozen plan grants before resolving changed plan terms, require canonical
calendar-valid period timestamps, and canonicalize IPv4-mapped IPv6 addresses
for geography and trusted-proxy resolution.

Dependencies: hard on M028; corrective over the M015/M018–M028 coordinator
publication/finalization, billing ledger, public statistics/directory, and
ingress-auth surfaces. No new dependency.

Deliverable boundary: an RAII published-attempt guard in the finite and
streaming coordinators that retains an interrupted terminal command on drop;
expired active split settlement; status-exact rollup success aggregation;
complete directory and shell validator folding with a genuine SHA-256 asset
digest; in-period plan-adjustment tagging; frozen grant replay lookup before
plan resolution; canonical period timestamp validation; shared IPv4-mapped
canonicalization; focused regressions; documentation; and planning records. No
schema, migration, configuration leaf, route, protocol, runtime, transport
ceiling, provider, capacity claim, historical closure/evidence, or
`scripts/qualification_sbc.py` change.

User or operator value: dropping a coordinator future after publication no
longer strands an account's active slot, reservation, or non-terminal durable
rows; late settlement of a long-running or recovered request debits usage
instead of silently dropping it; public statistics classify only success and
completed statuses as successes; page validators change when rendered
directory facts or operator assets change and asset URLs reflect the full
content; plan adjustments expire with their period; replayed plan grants stay
idempotent through plan edits; malformed period timestamps fail closed; and
mapped IPv6 clients resolve as IPv4 for geography and trusted proxies.

Exit conditions: all eight findings F21–F28 have passing path-level
regressions; coordinator cancellation convergence, billing settlement and
period rules, rollup success classification, page validators and asset
digests, and mapped-address handling are verified; full default and no-default
gates, serial Rust tests, Ruff, Pyright, tooling pytest, release-doc
validation, and `git diff --check` pass; planning records and citation guard
are registered.

Deferred work: any schema/index migration, runtime/transport-ceiling change,
provider fan-in, shared capacity queue, capacity qualification rerun, or new
HTTP status/route/protocol.

### Milestone 30 — Streaming handoff, public surface, freshness, and embedded serve corrective (cycle 4)

Class: infrastructure

Objective: close the seven evidence-backed defects found in the fourth
post-M029 bug-hunt cycle: resume a streaming publication interruption after the
durable commit already landed, preserve a forwarded provider terminal when a
downstream closes before terminal storage, fold provenance class and hidden
benchmark state into public page validators, canonicalize an IPv4-mapped
loopback peer for web-auth transport authorization, fail closed on catalog
freshness when the clock moves backwards, reject backslash protocol-relative
Markdown destinations, and validate deployment and capacity prerequisites in
the explicit-inference serve path.

Dependencies: hard on M029; corrective over the M015/M018–M029 coordinator
publication/finalization, public model page/comparison validators, web-auth
ingress, catalog freshness, Markdown, and embedded serve surfaces. No new
dependency.

Deliverable boundary: one shared post-commit publication resume for finite and
streaming dispatch; forwarded-terminal capture before cancellation
finalization; provenance-class and hidden-benchmark validator folding with a
recomputed presentation revision; IPv4-mapped loopback canonicalization in the
web-auth transport check; clock-regression-safe catalog freshness; one shared
two-separator Markdown predicate; embedded serve deployment and capacity
prerequisite validation; focused regressions; and planning records. No schema,
migration, configuration leaf, route, protocol, runtime, transport ceiling,
provider, capacity claim, historical closure/evidence, or
`scripts/qualification_sbc.py` change.

User or operator value: a streaming request whose durable publication committed
resumes its local claim instead of stranding active counts or reservations; a
client that closes after receiving the provider's terminal records the
completed outcome and settlement; public model and comparison validators change
when provenance or benchmark visibility changes; mapped IPv4 loopback browser
auth works on dual-stack listeners; catalog freshness fails closed on a
regressed clock; Markdown cannot link or embed off-origin through backslashes;
and embedded serving refuses the same deployment and capacity configurations
as the production factory.

Exit conditions: all seven findings F29–F35 have passing path-level
regressions; coordinator publication/terminal ownership, public validators,
web-auth ingress, catalog freshness, Markdown destination policy, and embedded
serve validation are verified; full default and no-default gates, serial Rust
tests, Ruff, Pyright, tooling pytest, release-doc validation, and
`git diff --check` pass; planning records and citation guard are registered.

Deferred work: any schema/index migration, runtime/transport-ceiling change,
provider fan-in, shared capacity queue, capacity qualification rerun, or new
HTTP status/route/protocol.

### Milestone 31 — Stream usage, comparison validator, conditional ETag, and member billing role corrective (cycle 5)

Class: infrastructure

Objective: close the four evidence-backed defects found in the fifth and final
post-M030 bug-hunt cycle: fold every observed usage fact when a cancelled,
interrupted, or midstream-failed stream records midstream usage; fold the
complete published-model option vocabulary into the comparison-page validator;
use the strict shared conditional-validator semantics for the authenticated
integration-profile ETag; and enforce the member role boundary for the member
billing panel and all six member money POST handlers.

Dependencies: hard on M030; corrective over the M015/M018–M030 streaming
usage/finalization, public comparison validator, authenticated integration
profile, and member billing surfaces. No new dependency.

Deliverable boundary: one shared streaming usage-field application helper for
terminal, midstream-error, and cancellation/drop folds; published-model
vocabulary folding in the comparison validator with a recomputed presentation
revision; strict shared conditional ETag matching for the integration profile;
member-only billing panel rendering and member-role gates on the five missing
member money POSTs; focused regressions; and planning records. No schema,
migration, configuration leaf, route, protocol, runtime, transport ceiling,
provider, settlement policy, capacity claim, historical closure/evidence, or
`scripts/qualification_sbc.py` change.

User or operator value: a cancelled stream that reported usage records every
cache, reasoning, and reported counter the provider delivered; adding, removing,
or reordering a published model invalidates the comparison page's ETag; the
integration profile rejects malformed conditional validators and honours `*` and
weak tags; and an administrator's account page works under accounting while
member-shaped money writes require a member session.

Exit conditions: all four findings F36–F39 have passing path-level regressions;
streaming usage folding, comparison and integration-profile validators, and the
member billing role boundary are verified; full default and no-default gates,
serial Rust tests, Ruff, Pyright, tooling pytest, release-doc validation, and
`git diff --check` pass; planning records and citation guard are registered.

Deferred work: any schema/index migration, runtime/transport-ceiling change,
provider fan-in, shared capacity queue, capacity qualification rerun, or new
HTTP status/route/protocol.

### Milestone 32 — Shared admission coordination lock scope

Class: infrastructure

Objective: replace the single global PostgreSQL advisory locks for shared fairness and raw-body budget operations with sorted, deduplicated, hashed key/row-scoped locks plus a narrow namespace gate for new tracked-key capacity checks, while preserving exact buckets, retry-after, state-capacity refusal, raw-body ceilings/TTLs, live node-lease fencing, and fail-closed behavior.

Dependencies: no hard dependency beyond closed M001–M031 and accepted ADRs; interface dependency on one shared internal keyed-lock/namespace helper with M036.

Deliverable boundary: keyed-lock helper and scoped fairness/raw-body paths in `rust/src/db/domains/coordination.rs`; focused PostgreSQL/loopback contention, exact-limit, lease-loss, cancellation, and residual-lock tests; docs. No schema/migration, config leaf, cap kind, queue, refusal, runtime, transport ceiling, default, or capacity claim.

User or operator value: unrelated admission principals and raw-body reservations no longer serialize behind one coordination lock, without changing any admission outcome or shared safety boundary.

Exit conditions: independent-key progress is demonstrated under a held peer lock; same-key and global-bucket exactness remains; tracked-key capacity insertion is atomic under its narrow gate; lease loss/cancellation fails closed and releases locks; no schema/config/cap/queue/refusal/runtime/ceiling change; gates pass.

Deferred work: current-HEAD representative contention measurement (M038); any capacity/ceiling decision (separate ADR).

### Milestone 33 — Concurrent settlement and top-up delivery drain

Class: infrastructure

Objective: let the existing single fenced `billing_delivery` leader drain due settlement deliveries and top-up requests with bounded concurrency and multiple bounded due batches per tick, while preserving compare-and-set state/attempt transitions, idempotency keys, retry/backoff/max-attempt/age classification, terminal-failure auto-top-up disablement, response bounds, truthful task outcomes, no network I/O inside a database transaction, and reserved fairness shares for plan-period expiry and each delivery duty.

Dependencies: no hard dependency beyond closed M001–M031 and accepted ADRs; interface dependency on the task-callback/cancellation seam with M034 and M035.

Deliverable boundary: code-owned in-flight/max-batch/deadline bounds and bounded concurrent multi-batch drain in `rust/src/billing/delivery.rs`, `rust/src/billing/payments.rs`, `rust/src/db/domains/billing_delivery.rs`, and the existing supervisor callback; deterministic tests with no fixed sleeps; docs. No schema/migration, config leaf, second scheduler, queue, new delivery semantics, runtime/ceiling change, or capacity claim.

User or operator value: settlement and top-up backlogs drain much faster inside the existing leader without duplicate delivery, lost idempotency, or starvation of period expiry.

Exit conditions: bounded parallel batches preserve CAS/idempotency/backoff/auto-topup and result recording; duplicate IDs are not posted in one pass; no network call occurs inside a transaction; cancellation/lease loss stops cleanly; each duty keeps a bounded fairness share; truthful task failure remains; gates pass.

Deferred work: representative failover/backlog measurement (M038); any delivery-policy change (out of scope).

### Milestone 34 — Bounded global task leader failover

Class: infrastructure

Objective: make global-task leadership failover bounded by a short code-owned lease instead of minutes: one 60 s production TTL with renewal derived at TTL/3 (20 s), continuous renewal while a callback is active, callback abort and refusal of further writes on renewal loss, database-time expiry and fencing unchanged, and exactly one new leader after expiry.

Dependencies: no hard dependency beyond closed M001–M031 and accepted ADRs; interface dependency on M033's callback cancellation behavior and M035's named callback duty seam.

Deliverable boundary: one code-owned TTL/renewal authority in `rust/src/coordination/mod.rs` (removing the independent `TASK_LEADER_RENEW_INTERVAL_S`), supervisor callback renewal/abort and lease-loss tests in `rust/src/task_supervisor.rs` and PostgreSQL/multi-instance fixtures, and docs. No schema/migration, config leaf, second scheduler, runtime/ceiling, or task-semantics change.

User or operator value: after a leader node fails, the next leader takes over within the bounded lease window instead of waiting about five minutes.

Exit conditions: production uses the single code-owned 60 s TTL and 20 s renewal cadence; renewal continues during active callbacks; lease loss aborts work and refuses writes; short-TTL fixture takeover allows no duplicate callback; no schema/config/runtime/ceiling change; gates pass.

Deferred work: representative failover timing measurement (M038); operator-tunable lease configuration (not added).

### Milestone 35 — Bounded operator and billing summary reads

Class: infrastructure

Objective: replace per-row and full-aggregate operator/billing reads with bounded batched reads and one additive diagnostic read-model refresh duty owned by the existing fenced `billing_delivery` leader, so `/admin/users`, `/admin/plans`, `/admin/billing`, and `/api/status` use bounded query counts and report complete, stale, in-progress, or unknown facts truthfully (never fabricating zero).

Dependencies: no hard dependency beyond closed M001–M031 and accepted ADRs; interface dependency on the M033/M034 task-callback duty seam; read-only compatibility with M037.

Deliverable boundary: typed batched admin user/plan reads; one additive paired SQLite/PostgreSQL migration after the baseline head (v90 SQLite / v91 PostgreSQL) creating only diagnostic summary/progress/finding storage with manifest/checksums/generated PostgreSQL artifacts; resumable bounded keyset refresh duty in the existing fenced callback; request-path reads from the diagnostic store; exact existing routes/fields (nullable unavailable counts in `/api/status`); non-authoritative read model that never repairs state; tests and docs. No existing ledger/settlement/delivery table change, config leaf, money-policy change, or new route/field.

User or operator value: operator pages and status scale with bounded work independent of user/plan/history size, with explicit freshness/unknown labels instead of misleading zeros or slow scans.

Exit conditions: admin user/plan pages issue constant bounded queries independent of row count; status/billing reads use the diagnostic summary and preserve exact response fields with null unavailable/stale values; migration/parity/checksum/read-compatibility/portability/idempotence guards pass; refresh duty is bounded, resumable, fenced, and stale-aware; request paths do no full scans and never repair; gates pass.

Deferred work: representative large-fixture measurement (M038); any authoritative billing redesign or background queue (out of scope).

### Milestone 36 — Shared authentication throttle and hash worker concurrency

Class: infrastructure

Objective: replace global PostgreSQL advisory locks for login, registration/invitation, and personal-token throttles with sorted, deduplicated, hashed key-scoped locks plus a narrow namespace capacity gate, and replace the fixed shared hash concurrency of 2 with one code-owned CPU-derived bounded Argon2 worker budget and semaphore, preserving exact throttle limits/windows/verdicts/status/Retry-After, CSRF/cookies, enumeration resistance, exact Argon2id parameters and dummy hash, and current-thread responsiveness.

Dependencies: no hard dependency beyond closed M001–M031 and accepted ADRs; interface dependency on M032's shared internal keyed-lock/namespace helper with a distinct authentication/throttle hash namespace.

Deliverable boundary: scoped shared throttle paths in `rust/src/db/domains/coordination.rs` and `rust/src/server/registration.rs` (and callers); one code-owned CPU-derived bounded worker budget in `rust/src/identity.rs` with floor preserving at least two workers when available, documented hard ceiling, bounded wait/refusal, and permit lifetime through blocking work/cancellation; focused concurrency/timing/enumeration/current-thread tests; docs. No schema/migration, config leaf, weaker Argon2 parameters, new auth route/verdict, queue, or runtime/ceiling change.

User or operator value: concurrent sign-in and registration work for unrelated accounts no longer serializes behind global locks, while hash CPU/memory stays bounded and unknown-user timing remains enumeration-resistant.

Exit conditions: unrelated throttle keys progress while same-key behavior remains exact; capacity gate preserves tracked-key bounds; bounded worker budget contains memory/CPU and fails closed with no stuck current-thread; Argon2 parameters/dummy hash and all auth/CSRF/status outcomes unchanged; no schema/config/auth weakening; gates pass.

Deferred work: representative auth burst measurement (M038); operator tuning of hash concurrency (not added).

### Milestone 37 — Financial write-path lock consolidation

Class: infrastructure

Objective: introduce an explicit internal locked-account guard/token discipline so each top-level money transaction locks its account row once and guarded helpers avoid repeated redundant `lock_account`, settings, and balance-cache row-lock statements, while preserving same-account serialization, canonical lock ordering, multi-account deterministic order, and every ledger/idempotency/shortfall/hold/expiry/CAS/auto-topup/payment-replay/balance-cache invariant.

Dependencies: no hard dependency beyond closed M001–M031 and accepted ADRs; independent of M032–M036; M035 only reads the unchanged read side.

Deliverable boundary: private locked-account guard/token discipline and conversion of top-level transactions/helpers in `rust/src/db/domains/billing_ledger.rs` and `billing_payments.rs`; standalone wrappers for existing test/other callers; lock-count/source-guard tests; docs. No schema/migration, config leaf, money policy, isolation-level change, or removal of same-account serialization.

User or operator value: financial write transactions do fewer redundant lock statements under same-account contention without weakening atomicity or changing any monetary outcome.

Exit conditions: each top-level money transaction locks the account once with canonical ordering; guarded helpers never repeat the lock; standalone wrappers remain correct; all financial replay/shortfall/hold/expiry/auto-topup/cache/trigger tests and new lock-count guards pass; no schema/config/policy/isolation change; gates pass.

Deferred work: representative financial-contention measurement (M038); any schema or policy change (out of scope).

### Milestone 38 — Current-HEAD cross-surface capacity qualification

Class: infrastructure

Objective: after M032–M037 close, extend only the non-shipping qualification runner with an additive clearly labelled capacity-audit mode and run the current final HEAD on representative Linux hardware with a real PostgreSQL service through the existing 51-cell matrix and cross-surface scenarios (admission coordination, delivery/top-up drain and failover, operator/billing reads, public site, authentication, financial writes, cancellation/outage/soak), retaining sanitized evidence and correctness audits without changing production behavior or claiming an unmeasured capacity envelope.

Dependencies: hard on M032–M037 closed; operational on representative Linux hardware and a real PostgreSQL service.

Deliverable boundary: additive `--capacity-audit` mode/report schema/sanitizer/tests in `scripts/qualification_public_scale.py` and `tests/tooling/`; cross-surface fixtures/scenarios/audits; retained reports and evidence index under `artifacts/qualification/public-production-m038/`; operator docs; closure record only after execution. Preserves the existing 51-cell `--run-matrix` contract, `--functional-only`, `--m008-reproduction`, historical M009/M020 evidence, and untouched `scripts/qualification_sbc.py`. No production code/schema/migration/config/runtime/ceiling/provider/cap/queue/refusal/route/protocol/public-figure/settlement-policy change.

User or operator value: operators get current-HEAD measured limits and correctness facts across the public service rather than relying on old-binary evidence or inferred defaults.

Exit conditions: M032–M037 are closed; representative current-HEAD matrix and capacity-audit reports are retained and sanitized; every scenario has correctness-audit outcomes and explicit unmeasured surfaces; existing mode/51-cell/historical contracts and tooling tests pass; full gates pass; docs state measured binding limits and no broader capacity guarantee; any needed production/ceiling change is stopped for a separate accepted ADR.

Deferred work: any runtime, transport-ceiling, provider-fan-in, admission/rate/default, cap/queue/refusal, schema, provider, or policy change (separate accepted decision); production defect fixes found during qualification (bounded corrective plan).

## 8. Cross-cutting requirements

- **Storage and migration:** SQLite v1-v87 migrations remain immutable and
  checksummed; schema manifest and parity test are the single authority. A
  schema change ships the manifest plus paired SQLite and PostgreSQL migrations
  when both backends own the table; backend-specific tables are declared. No
  automatic downgrade, dual write, or backend fallback.
- **Protocol and compatibility:** public API routes, status codes, headers,
  figures, CSP, and stored vocabularies are unchanged. M014's typed conflict is
  limited to multi-mode member self-service personal-upstream add/remove;
  administrator/operator HTTP and CLI add/remove remain available. Wire codecs
  and provider transport are untouched.
- **Security and auth:** no secret in config/log/error/DB beyond existing hashed
  credential state; PostgreSQL URLs come from the environment; shared throttles,
  sessions, CSRF, admin fences, and scope checks apply across nodes; multi mode
  refuses member self-service personal-upstream add/remove while administrator/
  operator/CLI add/remove with `require_self_service: false` remains available;
  existing public disclosure boundaries remain.
- **Concurrency, cancellation, recovery:** strict transactional commands own
  money/budgets/settlement; database-time leases with fencing own shared permits
  and singleton tasks; node crash releases leases/capacity and reconciliation is
  idempotent; tests synchronize on observable fixture/lease boundaries with
  bounded timeouts, never fixed sleeps; no transaction is held across a
  streaming response; request convergence invariant holds under disconnect,
  timeout, backpressure, and database failure.
- **Observability:** secret-free startup/health diagnostics report backend,
  cluster mode, node identity, schema version, lease leadership and database
  reachability; no prompts, bodies, credentials, cache keys, or per-user content
  enter logs or metrics.
- **Performance:** SQLite local path and runtime/ceilings stay unchanged;
  PostgreSQL/shared-coordination overhead is measured in Milestone 9; no
  unmeasured guarantee is published; hot rows and pool limits are explicit
  design/qualification items. Local functional-only startup/health evidence
  (Milestone 19) is separated from the representative-hardware serving-envelope
  matrix and is never a capacity claim.
- **Documentation and operations:** operator docs cover PostgreSQL config and
  env credential, schema migration/backup/PITR boundaries, multi-node topology
  and load balancing, shared limits/permit semantics (including partition
  overlap), task leader behavior, config/secret replication duty, personal-
  upstream limitation, and capacity evidence boundaries. Architecture deep
  dives change with code.
- **Capacity remediation boundary:** no new cap kind, queue, admission refusal,
  schema column, configuration leaf, routing score, or shared queue is added to
  the closed `routing-policy-capacity` M003 vocabulary; no semaphore is added to
  `providers/client_pool.rs`, and `routing.inflight_penalty` is never reused as
  a cap or queue. No provider fan-in, admission default, runtime flavour, or
  transport ceiling changes, and no capacity claim is made without fresh
  representative-hardware evidence and a separate accepted ADR under
  ADR-0039/ADR-0040.
- **Shared coordination lock scope:** keyed locks hash subject identifiers,
  remain sorted/deduplicated with reverse unlock, verify live node leases, fail
  closed, and use narrow namespace gates only for new tracked-key capacity
  checks. Exact global buckets retain their own serialization point; no raw
  account/address value appears in lock names.
- **Diagnostic read model and schema:** only M035 adds a schema change, one
  additive paired SQLite/PostgreSQL diagnostic migration after baseline v90/v91,
  with manifest/checksums/generated PostgreSQL artifacts/parity and read
  compatibility. Request paths issue bounded queries and no full scans; the
  read model is never authority, never repairs state, exposes explicit
  freshness/stale/in-progress/unknown facts, and never turns unknown into zero.
  `/api/status` keeps its exact fields with nullable unavailable counts.
- **Background duties:** one fenced leader owns each global task. M033 bounds
  concurrency inside the existing `billing_delivery` callback without a new
  scheduler or network-in-transaction; M034 makes the one leader TTL/renewal
  authority short and renews/aborts on lease loss; M035 reserves fairness for
  expiry/refresh/other duties. Strict monetary and authorization state is never
  lease-cached.
- **Auth and financial correctness:** M036 preserves exact throttle
  limits/windows/verdicts/status/Retry-After, CSRF/cookies, enumeration
  resistance, current-thread responsiveness, and exact Argon2id parameters and
  dummy hash while bounding worker CPU/memory; no authentication weakening or
  configuration leaf is added. M037 preserves same-account serialization,
  canonical multi-account lock order, ledger/idempotency/shortfall/hold/expiry/
  CAS/auto-topup/replay/cache invariants, and all money policy; no isolation or
  schema change.
- **Qualification evidence:** M038's additive mode preserves the existing
  51-cell `--run-matrix` contract, existing modes/default outputs, historical
  M009/M020 evidence, and untouched `scripts/qualification_sbc.py`. Reports are
  sanitized, bounded, machine-readable, fail closed on sanitization/validation
  failure, record correctness audits and explicit unmeasured surfaces, and set
  `qualification_evidence: true` only on representative Linux hardware with a
  real PostgreSQL service; functional-only/developer runs stay false and never
  support a capacity claim.

## 9. Verification strategy

- **Rust unit/contract tests:** backend-neutral contract suite runs against
  SQLite for every port; dual-backend suite runs against PostgreSQL after
  Milestone 6; concurrency tests use separate connections/processes and
  synchronize on database/fixture state, not fixed sleeps. All Rust suites run
  serial with `--test-threads=1`.
- **Schema/migration tests:** manifest introspection on both backends, parity
  failure injection, immutable checksum inventory, fresh migrate, idempotent
  re-run, version-ahead refusal, concurrent migrator lock.
- **Integration tests:** existing SQLite/local suites remain regression gates;
  multi-process PostgreSQL cluster tests cover budgets/ledger/settlement,
  fairness/throttles/member limits/raw-body budget, capacity permits, health/
  quota visibility, task leadership/fencing, sessions/CSRF/admin forms, node
  kill/lease expiry, DB outage fail-closed behavior, and the personal-upstream
  boundary: administrator HTTP and CLI add/remove remain available while member
  self-service HTTP add/remove is refused.
- **Request convergence:** deterministic fault-injection tests at lifecycle
  boundaries plus the high-concurrency reproduction with bounded reconciliation
  and no fixed sleeps.
- **Qualification:** loopback and paced-stream harness extended to PostgreSQL
  single-node and multi-node workloads, with machine-readable artifacts,
  failure/layer attribution, and correctness assertions during load; existing
  SQLite qualification regression included. Runner tests cover report shape and
  no-secret assertions. Local functional-only startup/health smokes (Milestone
  19) are labelled `functional_only` and `qualification_evidence: false`; they
  never substitute for representative-hardware matrix execution or correctness
  assertions.
- **Tooling/planning gates:** `cargo fmt`, strict Clippy default and
  no-default, `cargo check --no-default-features`, full serial test suite,
  locked release build and `cargo deny` when dependencies change, ruff,
  pyright, pytest tooling suite, release-doc validator where docs change, and
  `git diff --check`.
- **Capacity-remediation verification:** M032/M036 add held-peer-lock tests that
  prove unrelated keys progress while same-key exact limits, tracked-key
  capacity, lease loss, cancellation, and residual-lock cleanup hold with
  bounded timeouts and no fixed sleeps; M033/M034/M035 add bounded concurrent
  drain/CAS/idempotency/duplicate-leader tests synchronized on observed lease
  state, failover within the 60 s TTL bound, bounded query-count/freshness/
  unknown-read tests, and paired migration manifest/checksum/parity/read-
  compatibility/portability/idempotence guards; M037 adds transaction lock-count/
  source guards plus financial replay/shortfall/hold/expiry/auto-topup/cache/
  trigger and multi-session PostgreSQL tests. M038 adds runner mode/schema/
  sanitizer/representative-classification/correctness-gate tests, preserves the
  existing 51-cell/mode contract tests, and only closes on representative-host
  matrix plus capacity-audit reports whose correctness audits pass and whose
  unmeasured surfaces remain explicit; functional-only runs never qualify.

## 10. Risks and decision points

- **ADR-0041/0042/0043 are proposed.** Milestones 1-7 that depend on them stay
  blocked until accepted; ready milestones 8-12 are independent repository work.
  If a decision is rejected or materially changed, the roadmap and affected
  plans must be revised rather than implemented around them.
- **Porting 51 files is large and risky.** Domain slices must be horizontal:
  ported modules, contract tests, and SQLite regression together; never a
  big-bang cutover. If a slice reveals behavior that cannot be expressed without
  losing semantics, stop and revise the contract rather than hiding dialect
  logic in domain code.
- **SQLite serialization masks races.** Passing SQLite concurrency tests is not
  proof of PostgreSQL correctness. Milestone 4 must declare locking/atomic
  primitives per operation, and Milestone 6 must exercise concurrent PostgreSQL
  sessions; finding a race stops the backend milestone for a contract fix.
- **Schema drift between dialects.** Parity introspection and paired migration
  checks are mandatory; backend-specific tables must be explicit, and triggers
  must be verified by observable behavior, not SQL text equality.
- **PostgreSQL becomes a shared single point of failure.** HA/backup/PITR,
  connection capacity, TLS, and failover are operator-owned; EggPool fails
  closed and never falls back to SQLite. Documentation must be explicit.
- **Coordination contention and correctness.** Shared global counters and
  capacity permits are serialized shared-coordination hot paths; Milestone 9
  measured them on the representative Linux host and PostgreSQL 16.16 after
  `public-production` M023 fixed the snapshot-before-lock retry storm. The
  final matrix records residual PostgreSQL degradation and binding limits —
  PostgreSQL single 1,024-client cells returned 460/450 `500` responses with
  5,002 ms maximum pool waits, and PostgreSQL multi cells include 1,090–1,703
  errors at 1,024 plus residual `500`/`503` outcomes in paced 64 and fleet 256
  cells with aggregate pool waits up to 39,965,475 ms — while all correctness
  audits and bounded convergence pass. Operators must size from those measured
  limits and must not treat the matrix as a zero-error capacity guarantee; any
  throughput, pool, or transport-ceiling change needs a separate accepted ADR
  and evidence plan. Lease expiry during partition has a documented bounded
  overlap for capacity permits, while monetary/auth state never uses leases.
- **Hidden process-local state.** Milestone 7 must inventory every stateful
  limiter/throttle/cache/task; a missed bound silently multiplies with node
  count. The integration matrix should fail when a safety limit is node-local.
- **Personal-upstream and config divergence.** Cluster mode refuses member
  self-service writes and documents operator replication of config/secrets. A
  fleet with divergent configs can behave inconsistently; that is an operator
  deployment error with explicit startup/ops guidance, not something config
  storage solutions here should hide.
- **Provider upstream capacity.** Adding nodes multiplies EggPool concurrency but
  not the upstream account's quota or the operator's network budget. Shared
  per-account/provider caps prevent overrun; the operator still sizes upstream
  fan-in and quotas for the fleet.
- **Security blockers remain open.** `security-hardening` M006 needs a
  signature-authority ADR and key custody; `security-hardening` M008 needs an
  Eggress update permitting `russh >=0.65`, an accepted vendoring decision, or
  an accepted no-default-SSH decision; the deny exceptions must not be bypassed.
  These are not solved by this roadmap and must stay visible in releases.
- **Qualification hardware.** `public-deployment` M008 and
  `public-production` M009 need representative Linux hardware; a virtualized
  developer host supplies functional evidence only. No ceiling claim is made
  from an inadequate host.
- **Functional-only evidence boundary.** `public-production` M019 is closed on
  local SQLite and disposable local PostgreSQL startup/health smokes labelled
  `functional_only`; those reports are not capacity, latency, throughput,
  failover, reconciliation, or serving-envelope evidence and do not close the
  `public-production` M008 convergence condition or `public-production` M009's
  representative-hardware requirement.
- **Payment external condition.** The live operator billing run remains external
  to the repository; tests and procedures reduce risk but cannot substitute.
- **Exact global bucket remains a serialization point.** M032 narrows unrelated
  lock coupling but cannot remove serialization of an exact deployment-wide
  global admission bucket. Do not add a queue, new cap kind, routing score, or
  semaphore to hide that limit; any policy change needs a separate decision.
- **Delivery is at-least-once with idempotency, not exactly once.** M033's
  concurrent drain can duplicate a network delivery attempt under lease/failure
  ambiguity; CAS state/attempt gates and idempotency keys must keep ledger/state
  effects single. Tests must assert no duplicate accounting effect, not claim
  exactly-once transport.
- **Shorter leader TTL increases renewal writes and overlap risk.** M034 must
  keep one renewal authority, renew during active callbacks, and abort on lease
  loss; a paused ex-leader can overlap within expiry, so database-time expiry,
  fencing epochs, and lease-loss checks remain mandatory. Monetary/auth state
  never becomes lease-cached.
- **Diagnostic read-model freshness and migration risk.** M035's summary can be
  stale, in progress, or unavailable during refresh/failure; it must say so and
  return null/unavailable rather than zero, must never repair or decide money,
  and its additive migration must obey immutable SQLite history, generated
  PostgreSQL artifacts, manifest/checksum/parity guards, and rollback-safe
  unused-state behavior.
- **Hash worker budget and current-thread responsiveness.** M036's CPU-derived
  bounded worker budget controls Argon2 memory/CPU but can refuse or wait under
  saturation; permits must span blocking work/cancellation without stalling the
  current-thread runtime, and Argon2 parameters/dummy-hash/enumeration behavior
  must not be weakened or hidden behind a config leaf.
- **Financial lock consolidation is correctness-sensitive.** M037 removes only
  redundant lock statements inside an already locked transaction; it must not
  weaken same-account serialization, canonical lock ordering, standalone
  wrappers, or any ledger/payment invariant. A lock-count or ordering failure
  stops the change rather than waiving the guard.
- **Current-HEAD qualification needs real hardware.** M038 cannot close on a
  developer/virtualized host, functional-only smoke, old M009/M020 binary, or
  local SQLite evidence. Representative Linux hardware and a real PostgreSQL
  service must execute the final binary; any suggested runtime/ceiling/default/
  cap/policy change stops for a separate accepted ADR, and historical evidence
  stays immutable.
- **Callback/helper rebase interfaces.** M032/M036 share one private helper and
  M033/M034/M035 share one supervisor callback seam; parallel work must not
  create duplicate lock/TTL/duty authorities or diverge from the named interface
  contracts. Rebase and keep one owner per contract.

## 11. Completion definition

This roadmap closes only when:

- ADR-0041, ADR-0042, and ADR-0043 are accepted and their canonical amendments
  applied (or the affected milestones are revised/withdrawn by a later decision);
- public profiles require concrete enabled-account facts and no unverifiable
  attestation; personal accounts follow the same real gates;
- the shared persistence contract and schema authority are in force, raw SQL
  lives only in backend adapters, a PostgreSQL backend runs a single-node public
  instance with dual-backend contract/concurrency and schema-parity evidence,
  and SQLite local behavior/schema are unchanged;
- explicit multi-instance public serving works across nodes with shared limits,
  capacity, health/quota visibility, singleton task leadership, strict monetary
  atomicity, refusal of member self-service personal-upstream add/remove, and
  continued administrator/operator/CLI add/remove availability with
  `require_self_service: false`, with no runtime/ceiling change without its own
  accepted decision;
- high-concurrency pending-request convergence is fixed and regression-tested;
- Milestone 9 serving-envelope qualification evidence records measured per-node
  and fleet behavior and limits on representative hardware, with no unsupported
  guarantee; Milestone 19's closed functional-only local SQLite/PostgreSQL
  startup evidence is retained separately and does not substitute for it;
- the security-hardening implemented milestones are honestly closed or have
  corrective plans, and the blocked M006/M008 decisions remain visible and
  unwaived;
- payment-boundary repository evidence and operator procedure are complete, and
  presentation milestones are closed;
- all default/no-default checks, strict Clippy, serial tests, tooling guards,
  dependency policy, release-doc validation where applicable, and closure
  records are complete.

Capacity remediation completion addition: this roadmap also closes only when
M032–M037 are implemented and closed with closure records; M038 is implemented
and closed only after representative Linux hardware and a real PostgreSQL
service execute the final-HEAD 51-cell matrix and cross-surface capacity-audit
scenarios with sanitized reports, passing correctness audits, and explicit
unmeasured surfaces; all focused, default/no-default, tooling, and release-doc
gates pass; no unmeasured capacity guarantee is published; and no runtime,
transport-ceiling, provider-fan-in, admission/rate/default, cap/queue/refusal,
route, protocol, money-policy, or schema/configuration change lands beyond
M035's additive paired diagnostic migration. M001–M031 closed history,
M009/M020 evidence, closure records, accepted ADRs, and
`scripts/qualification_sbc.py` remain unchanged; the live operator billing run
remains a separate external condition.

## 12. Milestone status

| Milestone | Status | Implementation plan | Closure record | Blockers |
|---|---|---|---|---|
| public-production M001 — retire upstream redistribution attestation | closed | [001](implementation/public-production/001-retire-upstream-redistribution-attestation.md) | [001](closure/public-production/001-status.md) | — |
| public-production M002 — shared persistence contract and schema authority | closed | [002](implementation/public-production/002-shared-persistence-contract-and-schema-authority.md) | [002](closure/public-production/002-status.md) | — |
| public-production M003 — port identity and control-plane persistence | closed | [003](implementation/public-production/003-port-identity-and-control-plane-persistence.md) | [003](closure/public-production/003-status.md) | — |
| public-production M004 — port money, budget, and admission persistence | closed | [004](implementation/public-production/004-port-money-budget-and-admission-persistence.md) | [004](closure/public-production/004-status.md) | — |
| public-production M005 — port public, telemetry, health, and read-model persistence | closed | [005](implementation/public-production/005-port-public-telemetry-health-and-read-model-persistence.md) | [005](closure/public-production/005-status.md) | — |
| public-production M006 — PostgreSQL backend for single-node public deployments | closed | [006](implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md) | [006](closure/public-production/006-status.md) | — |
| public-production M007 — multi-instance public serving over PostgreSQL | closed | [007](implementation/public-production/007-multi-instance-public-serving-over-postgresql.md) | [007](closure/public-production/007-status.md) | — |
| public-production M008 — pending-request convergence at high concurrency | closed (through M020) | [008](implementation/public-production/008-pending-request-convergence-at-high-concurrency.md) | [008](closure/public-production/008-status.md) | — (the original closure record remains conditionally closed; its Linux paced-stream 1,024/1,025 reproduction and exact attribution condition is observed through public-production M020) |
| public-production M009 — public-scale serving-envelope qualification on PostgreSQL and multi-instance | closed | [009](implementation/public-production/009-public-scale-qualification-on-postgresql-and-multi-instance.md) | [009](closure/public-production/009-status.md) | — (51 cells executed on representative Linux hardware and PostgreSQL 16.16; raw degradation and binding limits recorded truthfully; the exposed coordination defect is corrected by public-production M023) |
| public-production M010 — security hardening closure and decision gates | closed | [010](implementation/public-production/010-security-hardening-closure-and-decision-gates.md) | [010](closure/public-production/010-status.md) | — |
| public-production M011 — payment-boundary qualification evidence | closed | [011](implementation/public-production/011-payment-boundary-qualification-evidence.md) | [011](closure/public-production/011-status.md) | — |
| public-production M012 — public presentation milestone closure | closed | [012](implementation/public-production/012-public-presentation-milestone-closure.md) | [012](closure/public-production/012-status.md) | — |
| public-production M013 — PostgreSQL fail-closed execution and persistence contract corrective | closed | [013](implementation/public-production/013-postgresql-fail-closed-and-contract-execution-corrective.md) | [013](closure/public-production/013-status.md) | — |
| public-production M014 — multi-instance leadership, upstream boundary, and convergence corrective | closed | [014](implementation/public-production/014-multi-instance-leadership-and-upstream-boundary-corrective.md) | [014](closure/public-production/014-status.md) | — |
| public-production M015 — financial atomicity, replay-key scope, and hold-expiry corrective | closed | [015](implementation/public-production/015-financial-atomicity-replay-and-hold-expiry-corrective.md) | [015](closure/public-production/015-status.md) | — |
| public-production M016 — persistence boundary, closure evidence, and changelog corrective | closed | [016](implementation/public-production/016-persistence-boundary-and-closure-evidence-corrective.md) | [016](closure/public-production/016-status.md) | — |
| public-production M017 — capacity-permit production wiring corrective | superseded | [017](implementation/public-production/017-capacity-permit-production-wiring-corrective.md) | — | Superseded by public-production M018; the closed `routing-policy-capacity` M003 interface is consumed by M018 with the existing v88 shared permit tables |
| public-production M018 — shared lease-backed capacity permits | closed | [018](implementation/public-production/018-shared-lease-backed-capacity-permits.md) | [018](closure/public-production/018-status.md) | — |
| public-production M019 — functional public-scale qualification on local PostgreSQL and SQLite | closed | [019](implementation/public-production/019-functional-public-scale-qualification-on-local-postgresql.md) | [019](closure/public-production/019-status.md) | — |
| public-production M020 — finalization-supervisor and PostgreSQL pool diagnostics corrective | closed | [020](implementation/public-production/020-finalization-supervisor-and-postgresql-pool-diagnostics-corrective.md) | [020](closure/public-production/020-status.md) | — |
| public-production M021 — PostgreSQL shared-SQL read-path compatibility corrective | closed | [021](implementation/public-production/021-postgresql-shared-sql-read-path-compatibility-corrective.md) | [021](closure/public-production/021-status.md) | — |
| public-production M022 — crash reconciliation billing split release corrective | closed | [022](implementation/public-production/022-crash-reconciliation-billing-split-release-corrective.md) | [022](closure/public-production/022-status.md) | — |
| public-production M023 — PostgreSQL shared-coordination lock ordering and concurrency corrective | closed | [023](implementation/public-production/023-postgresql-shared-coordination-lock-ordering-and-concurrency-corrective.md) | [023](closure/public-production/023-status.md) | — |
| public-production M024 — PostgreSQL pool coherence and qualification-evidence corrective | closed | [024](implementation/public-production/024-postgresql-pool-coherence-and-qualification-evidence-corrective.md) | [024](closure/public-production/024-status.md) | — (M009 evidence erratum; no full matrix rerun) |
| public-production M025 — PostgreSQL coordination hot-path scaling improvement | closed | [025](implementation/public-production/025-postgresql-coordination-hot-path-scaling-improvement.md) | [025](closure/public-production/025-status.md) | hard M024; improvement only, no capacity claim |
| public-production M026 — overload BackendBusy mapping and operator scaling guidance | closed | [026](implementation/public-production/026-overload-backend-busy-mapping-and-scaling-guidance.md) | [026](closure/public-production/026-status.md) | hard M024; interface M025 |
| public-production M027 — persistence, qualification, and guard corrective (cycle 1) | closed | [027](implementation/public-production/027-persistence-qualification-and-guard-corrective.md) | [027](closure/public-production/027-status.md) | hard M026; corrective over M020–M026 persistence, qualification, and guard surfaces |
| public-production M028 — shared fairness, PostgreSQL contention, and lifecycle corrective (cycle 2) | closed | [028](implementation/public-production/028-shared-fairness-postgresql-contention-and-lifecycle-corrective.md) | [028](closure/public-production/028-status.md) | hard M027; corrective over M018–M027 shared-coordination, publication, finalization, generation-factory, and persistence surfaces |
| public-production M029 — coordinator cancellation, billing ledger, and public-surface corrective (cycle 3) | closed | [029](implementation/public-production/029-coordinator-cancellation-billing-ledger-and-public-surface-corrective.md) | [029](closure/public-production/029-status.md) | hard M028; corrective over M015/M018–M028 coordinator publication/finalization, billing ledger, public statistics/directory, and ingress-auth surfaces |
| public-production M030 — streaming handoff, public surface, freshness, and embedded serve corrective (cycle 4) | closed | [030](implementation/public-production/030-streaming-handoff-public-surface-freshness-and-embedded-serve-corrective.md) | [030](closure/public-production/030-status.md) | hard M029; corrective over M015/M018–M029 coordinator publication/finalization, public model page/comparison validators, web-auth ingress, catalog freshness, Markdown, and embedded serve surfaces |
| public-production M031 — stream usage, comparison validator, conditional ETag, and member billing role corrective (cycle 5) | closed | [031](implementation/public-production/031-stream-usage-comparison-validator-conditional-etag-and-member-billing-role-corrective.md) | [031](closure/public-production/031-status.md) | hard M030; corrective over M015/M018–M030 streaming usage/finalization, public comparison validator, authenticated integration profile, and member billing surfaces |
| public-production M032 — shared admission coordination lock scope | closed | [032](implementation/public-production/032-shared-admission-coordination-lock-scope.md) | [032](closure/public-production/032-status.md) | — |
| public-production M033 — concurrent settlement and top-up delivery drain | closed | [033](implementation/public-production/033-concurrent-settlement-and-top-up-delivery-drain.md) | [033](closure/public-production/033-status.md) | — |
| public-production M034 — bounded global task leader failover | closed | [034](implementation/public-production/034-bounded-global-task-leader-failover.md) | [034](closure/public-production/034-status.md) | — |
| public-production M035 — bounded operator and billing summary reads | closed | [035](implementation/public-production/035-bounded-operator-and-billing-summary-reads.md) | [035](closure/public-production/035-status.md) | — |
| public-production M036 — shared authentication throttle and hash worker concurrency | closed | [036](implementation/public-production/036-shared-authentication-throttle-and-hash-worker-concurrency.md) | [036](closure/public-production/036-status.md) | — |
| public-production M037 — financial write-path lock consolidation | closed | [037](implementation/public-production/037-financial-write-path-lock-consolidation.md) | [037](closure/public-production/037-status.md) | — |
| public-production M038 — current-HEAD cross-surface capacity qualification | blocked | [038](implementation/public-production/038-current-head-cross-surface-capacity-qualification.md) | — | hard: public-production M032–M037; operational: representative Linux hardware and a real PostgreSQL service |

Capacity remediation M032–M037 closure note (baseline `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979`): `public-production` M032–M037 are implemented and closed through `plans/closure/public-production/032-status.md` through `plans/closure/public-production/037-status.md`. M032 scopes shared fairness and raw-body coordination to hashed namespace keys with narrow new-principal gates; M033 replaces sequential delivery with bounded concurrent multi-batch drain and named per-duty shares; M034 sets one code-owned 60-second leader TTL with TTL/3 renewal and abort-on-lease-loss; M035 removes admin N+1 reads, adds one additive paired diagnostic migration (SQLite v91 / PostgreSQL v92) and a bounded fenced summary refresh with explicit unknown/stale/in-progress states; M036 scopes shared authentication throttle locks and derives one CPU-bounded Argon2 worker budget; and M037 consolidates financial write-path locking behind one transaction-scoped locked-account guard while preserving strict same-account serialization. `public-production` M038 remains blocked on representative Linux hardware and a real PostgreSQL service; no representative capacity claim, runtime/transport-ceiling change, cap/queue/refusal change, or accepted-ADR change landed.

Capacity remediation reopening note (baseline `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979`): the capacity audit found that the current implementation is not yet qualified as a high-concurrency public inference router and registered seven bounded implementation plans under `plans/implementation/public-production/`. M032–M037 are ready production-remediation plans over existing owners; M038 is the non-shipping current-HEAD cross-surface qualification and remains blocked until M032–M037 close and representative Linux hardware plus a real PostgreSQL service execute the final-HEAD matrix and capacity-audit scenarios. M001–M031 milestone bodies, closure notes, closure records, and historical M009/M020 evidence remain immutable. No runtime, transport-ceiling, provider-fan-in, admission/rate default, cap/queue/refusal, route, protocol, schema, migration, configuration leaf, accepted ADR, or capacity claim is created by this registration; M035 alone plans one additive paired diagnostic migration at implementation time, M038 preserves the existing 51-cell and historical qualification contracts, and `scripts/qualification_sbc.py` remains untouched.

Milestone 013–016 closure note (2026-12-17, baseline `6c6913b8`): M013–M016 are implemented and closed through `plans/closure/public-production/013-status.md` through `plans/closure/public-production/016-status.md`. M013 supplies the shared PostgreSQL validation owner and database UTC helper; M014 closes the leadership, upstream-boundary, and convergence corrective while M008 remains conditionally closed and M009 remains blocked; M015 closes the financial atomicity/replay/hold-expiry corrective and advances the schema head to v89; and M016 closes the persistence-boundary, ignored-count, architecture, and changelog corrective while observing v89. M017 remains blocked after `routing-policy-capacity` M003 closed through `plans/closure/routing-policy-capacity/003-status.md`: the closed M003 cap interface is process-owned and differs from M017's planned shared PostgreSQL permit, node-lease fence, expiry, and cleanup contract, so M017's stop condition applies pending a revised plan or a separate shared-capacity decision.

Milestone 017 supersession and Milestone 018 registration note (2026-12-17, baseline `31b7111e`): `public-production` M017 is superseded by `public-production` M018 because the closed `routing-policy-capacity` M003 interface is process-owned. M018 is registered ready as the shared lease-backed capacity permit plan; it consumes the closed cap vocabulary read-only, reuses the existing v88 `coordination_capacity_permits` and `coordination_leases` tables, expects no schema migration, keeps single-mode/local caps process-owned, and leaves `public-production` M009 blocked on its representative-hardware and PostgreSQL service condition.

Milestone 018 closure note (2026-12-17, baseline `31b7111e`): `public-production` M018 is implemented and closed through `plans/closure/public-production/018-status.md`. Multi-mode admission acquires, renews, releases, and prunes shared lease-backed permits over the existing v88 `coordination_capacity_permits` and `coordination_leases` tables, consuming `routing-policy-capacity` M003's closed `provider`, `provider_model`, and `account` vocabulary read-only; one short serializable transaction enforces every applicable key all-or-nothing in canonical order, joins active usage to the current unexpired node lease with matching epoch, fences renew and release by permit id, node id, node epoch, and fencing epoch, uses database-time expiry, bounds cleanup with a scalar count, releases the local lease and reuses the existing overflow/reselect on a full cap, and fails closed on database or lease loss with no local fallback. PostgreSQL coordination transactions replay at most eight times on serialization failure with a fresh snapshot, fence, cancellation, and trace validation each attempt; single mode and SQLite keep the process-owned `CapacityRegistry` and execute no shared capacity SQL. The six two-node production-path tests, direct PostgreSQL checks, focused and full serial workspace suites, strict Clippy, no-default check/clippy, tooling, schema-generation, and release-doc gates pass on disposable local PostgreSQL 17.12 only. No schema, migration, checksum, configuration leaf, route, body/status, dependency, runtime, transport ceiling, financial, or coordination-service change landed; M007's closure is unchanged, M017 remains superseded, and M009 remains blocked on its representative-hardware and PostgreSQL service condition.

Milestone 009 scope split and Milestone 019 closure note (2026-12-17, baseline `d61f67ae`): `public-production` M009 was narrowed to the representative-hardware serving-envelope qualification on PostgreSQL and multi-instance and at that baseline remained `blocked` on `public-production` M008 full closure, representative Linux hardware, and a real PostgreSQL service. `public-production` M019 is implemented and closed through `plans/closure/public-production/019-status.md`: the non-shipping `scripts/qualification_public_scale.py --functional-only` path renders per-node configs with unique loopback ports, validates every config through the shipped parser, runs the SQLite single health smoke, and runs PostgreSQL single or two-node startup health only when `EGGPOOL_QUALIFICATION_DATABASE_URL` supplies a disposable local PostgreSQL database; without it PostgreSQL stays parser-only and blocked. Three retained functional-only reports label `evidence_class: functional_only`, `qualification_evidence: false`, keep all 51 matrix cells `not_run` with `functional_only_is_not_qualification`, record `child_reaped: true`, and make no capacity, latency, throughput, failover, reconciliation, or serving-envelope claim. Focused and full tooling tests, ruff, pyright, release-doc validation, and `git diff --check` pass; no production runtime, schema, migration, configuration leaf, protocol, route, status, dependency, or ceiling change landed, `scripts/qualification_sbc.py` is unchanged, `public-production` M008 remains conditionally closed, and historical M009 evidence reports stay unchanged with a split note.

Milestone 020, 021, 022, 023, and 009 closure note (2026-12-24, baseline `d61f67ae`): `public-production` M020 is implemented and closed through `plans/closure/public-production/020-status.md`: the additive bounded `finalization_supervisor` and process-local PostgreSQL `database_pool` diagnostics and the non-shipping paced-stream reproduction are in place, and the final release binary rerun on the representative Linux host passed both 1,024 and 1,025 runs with zero pending requests, zero active reservations, and zero active splits (1,024 HTTP 200 at 1,024; 1,024 HTTP 200 plus one transport error at 1,025, recorded truthfully). `public-production` M021 is implemented and closed through `plans/closure/public-production/021-status.md`: shared read SQL uses portable conditional aggregates and typed nullable filters, with executable SQLite/PostgreSQL read-compatibility coverage and a static portability guard. `public-production` M022 is implemented and closed through `plans/closure/public-production/022-status.md`: bounded startup crash reconciliation releases active billing splits on interrupted requests without posting ledger entries or moving balances, and the matrix node-kill cells converge with zero active splits. `public-production` M023 is implemented and closed through `plans/closure/public-production/023-status.md`: PostgreSQL shared-coordination transactions acquire sorted session advisory locks before `BEGIN` so the serializable snapshot follows the lock wait, eliminating the multi-instance 503 retry storm exposed by M009 while preserving serializable isolation, lease/fencing semantics, and fail-closed behavior. `public-production` M009 is implemented and closed through `plans/closure/public-production/009-status.md`: all 51 cells executed on the representative Linux host and PostgreSQL 16.16 on the final binary, correctness audits pass, and raw load-cell latencies, error counts, pool waits, and residual PostgreSQL degradation across single-instance and multi-instance cells are recorded as measured binding limits rather than a capacity guarantee. Milestone 8's roadmap row closes through M020 while its closure record stays conditionally closed and immutable. The roadmap is closed; no runtime, transport-ceiling, schema, migration, configuration-leaf, route, or dependency change was authorized by this closure.

Milestone 024, 025, and 026 implementation and closure note (2026-12-25, baseline `d61f67ae`): `public-production` M024 is implemented and closed through `plans/closure/public-production/024-status.md`: the PostgreSQL pool state is one mutex-protected invariant with coherent diagnostics, capacity permit acquisition pre-locks the node advisory key, qualification sanitization depth is 8 so per-node status and category counts survive, runtime diagnostics validation rejects malformed or incoherent pool snapshots, the M009 evidence index carries an appended erratum with exact recounted figures while every retained report and historical closure remains unchanged, and the token-rate publication metadata plus concurrent PostgreSQL regression match multi-mode shared coordination. `public-production` M025 is implemented and closed through `plans/closure/public-production/025-status.md`: per-slot bounded prepared-statement caches, lazy fallible identity retrieval, typed shared/exclusive session locks with read-only live-lease verification and renewal as sole node-lease writer, and expiry-filtered coordination reads with bounded pruning reduce avoidable hot-path work without changing exact limits, fail-closed fencing, schema, configuration, runtime, or ceilings. `public-production` M026 is implemented and closed through `plans/closure/public-production/026-status.md`: direct PostgreSQL `BackendBusy` publication/finalization failures map to HTTP 503, `Retry-After: 5`, and stable `service_busy` code through one response helper and a typed supervisor channel, while operator guidance states the ADR-0039/ADR-0040 ceilings, pool behavior, measured M009 limits, and overload boundaries without claiming a capacity SLA. Focused and full serial workspace suites, strict Clippy default and no-default, no-default check, disposable PostgreSQL tests, tooling checks, release-document validation, and `git diff --check` pass. No schema, migration, checksum, configuration leaf, route, dependency, runtime flavour, transport ceiling, or capacity qualification rerun landed; M006/M007/M009/M018/M020/M023 closures stay immutable, and the roadmap is closed.

Milestone 027 implementation and closure note (2026-12-25, baseline `856d6b48`): `public-production` M027 is implemented and closed through `plans/closure/public-production/027-status.md`: backend-aware SQL row error mapping keeps SQLite busy as `DatabaseError::Busy` while PostgreSQL serialization stays `BackendBusy`, the finalization drain waits for retained work to reach quiescence before reporting a recorded failure while the R004 lifetime failure record still keeps a failed old generation resident in `FailedClose`, qualification sanitization preserves token metrics and redacts prose secrets while bounded keys never collide, raw report validation enforces bounds and unique cell IDs before sanitization, `psql` timeouts convert to a recorded provisioning failure, the active-reservation audit counts each violation once, live-lease waits are required at all four scenario call sites, the PostgreSQL portability guard scans every schema file and mixed boolean aggregates while the gating guard inventories every ignored URL-gated test, and reconciliation excludes terminal requests with active billing splits from converged selection. Focused and full serial workspace suites, strict Clippy default and no-default, no-default check, Ruff, Pyright, tooling pytest, release-document validation, and `git diff --check` pass. No schema, migration, checksum, configuration leaf, route, protocol, dependency, runtime, transport ceiling, provider, capacity-claim, historical closure/evidence, or `scripts/qualification_sbc.py` change landed; M009/M020–M026 closures remain immutable, and the roadmap remains closed.

Milestone 028 implementation and closure note (2026-12-26, baseline `5d234a37`): `public-production` M028 is implemented and closed through `plans/closure/public-production/028-status.md`: shared multi-mode fairness certification is non-consuming, lease-fenced, snapshot-read, and never touches the legacy principal bucket; concurrent duplicate publication returns one `Published` plus one idempotent outcome through a bounded unique-conflict retry with one row per artifact; PostgreSQL sessions carry a five-second `lock_timeout` with `55P03`/`57014` classified as busy and the migration advisory lock temporarily unbounded with explicit restore and lease discard; both endpoint mappers route wrapped finalization database busy to the overload response; the generation factory's wire-preference swap is RAII-safe on drop, panic, and cancellation; leader, raw-body, and quota guard drops use captured runtime handles; reconciliation classification executes one snapshot read; and zero-capacity PostgreSQL pools are rejected as configuration. Focused and full serial workspace suites, strict Clippy default and no-default, no-default check, Ruff, Pyright, tooling pytest, release-document validation, and `git diff --check` pass; focused live PostgreSQL checks ran on a disposable local PostgreSQL 17.12 instance. No schema, migration, checksum, configuration leaf, route, protocol, dependency, runtime, transport ceiling, provider, capacity-claim, historical closure/evidence, or `scripts/qualification_sbc.py` change landed; M009/M020–M027 closures remain immutable, and the roadmap remains closed.

Milestone 029 implementation and closure note (2026-12-26, baseline `bfd61a78`): `public-production` M029 is implemented and closed through `plans/closure/public-production/029-status.md`: a published attempt dropped between durable publication and terminal handoff retains an interrupted request command that releases its selection claim and converges the request, attempt, reservation, and active count; an expired active reservation split settles its usage instead of silently dropping it; rollup-backed public statistics count only completed and success statuses as successes; public directory and shell validators fold every rendered directory fact and operator asset digest, with the asset digest derived from SHA-256 over the full content; in-period plan adjustments expire with their period grant while off-period adjustments remain bucket credit; a rail-reference plan-grant replay is answered from the frozen posting before current plan terms are resolved; plan-period bounds require canonical calendar-valid UTC timestamps; and IPv4-mapped IPv6 addresses canonicalize to IPv4 for geography and trusted-proxy resolution. Focused and full serial workspace suites, strict Clippy default and no-default, no-default check, Ruff, Pyright, tooling pytest, release-document validation, and `git diff --check` pass. No schema, migration, checksum, configuration leaf, route, protocol, dependency, runtime, transport ceiling, provider, capacity-claim, historical closure/evidence, or `scripts/qualification_sbc.py` change landed; M009/M020–M028 closures remain immutable, and the roadmap remains closed.

Milestone 030 implementation and closure note (2026-12-26, baseline `3de741d8`): `public-production` M030 is implemented and closed through `plans/closure/public-production/030-status.md`: finite and streaming publication share one post-commit resume that converts the interrupted claim and restores the receipt flags without compensating a committed publication; `StreamingExecution::complete` stores a pending forwarded provider terminal before a non-delivered outcome so completion and settlement survive a downstream close; public model and comparison validators fold provenance class and benchmark hidden state and the presentation revision is recomputed; IPv4-mapped loopback peers canonicalize before the web-auth transport check; catalog freshness rejects a refresh timestamp later than `now`; Markdown refuses every slash/backslash two-separator protocol-relative destination; and `serve_listener_with_inference` validates deployment and capacity prerequisites before startup effects. Focused and full serial workspace suites, strict Clippy default and no-default, no-default check, Ruff, Pyright, tooling pytest, release-document validation, and `git diff --check` pass. No schema, migration, checksum, configuration leaf, route, protocol, dependency, runtime, transport ceiling, provider, capacity-claim, historical closure/evidence, or `scripts/qualification_sbc.py` change landed; M009/M020–M029 closures remain immutable, and the roadmap remains closed.

Milestone 031 implementation and closure note (2026-12-26, baseline `dafc4c53`): `public-production` M031 is implemented and closed through `plans/closure/public-production/031-status.md`: terminal, midstream-error, and cancellation/drop streaming folds share one bounded usage-field helper so a cancelled stream records every observed cache, reasoning, and reported counter; the comparison validator folds the complete published-model option vocabulary and the presentation revision is recomputed; the authenticated integration profile uses the strict shared conditional ETag matcher with weak-tag, list, multi-line, wildcard, and malformed-validator coverage; and the member billing panel and all six member money POSTs require a member session while an administrator keeps the console and `/admin/billing`. Focused and full serial workspace suites, strict Clippy default and no-default, no-default check, Ruff, Pyright, tooling pytest, release-document validation, and `git diff --check` pass. No schema, migration, checksum, configuration leaf, route, protocol, dependency, runtime, transport ceiling, provider, settlement policy, capacity-claim, historical closure/evidence, or `scripts/qualification_sbc.py` change landed; M009/M020–M030 closures remain immutable, and the roadmap remains closed.
