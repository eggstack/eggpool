# ADR-0043: Multi-instance public serving over shared PostgreSQL state

Status: accepted

Date: 2026-12-17

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 4, 13, and 14)
- `plans/000-long-term-specification.md#5-performance-posture`
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md`

Related decision records:

- `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`
  (hard dependency: the shared persistence contract and PostgreSQL backend)
- `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md`
  (Option C's rejection of shared-SQLite scale-out is qualified only as stated
  below; the evidence gate remains)
- `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`
  (runtime flavour and transport ceilings unchanged)
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (operator-owned ingress, profile separation, fail-closed exposure)
- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`

Affected subsystem roadmaps:

- `plans/subsystems/public-production-roadmap.md`
- `plans/subsystems/public-deployment-roadmap.md`
- `plans/subsystems/routing-policy-capacity-roadmap.md`
- `plans/subsystems/deployment-capacity-roadmap.md`
- `plans/subsystems/request-admission-wire-roadmap.md`

## Context

A public EggPool instance must grow toward thousands of concurrent users while
keeping one shared routing and authorization implementation for local and public
profiles. The current process has several hard single-process facts:

- The HTTP runtime uses one `current_thread` Tokio runtime
  (`rust/src/main.rs`) and the transport configures 1,024 connections and 1,024
  in-flight requests (`rust/src/server/mod.rs`). ADR-0040 measured this
  configuration and confirmed the runtime and ceiling values stay unchanged; the
  per-process ceilings are not removed here.
- SQLite exposes one connection behind one serialized gate. ADR-0039 rejected
  scaling out over shared SQLite because budgets, prepaid balances, settlement
  records, reservations, and routing claims would double-spend or diverge across
  processes. ADR-0042 supplies one shared repository contract with a PostgreSQL
  backend, which removes that storage objection for shared state.
- Admission fairness buckets are process-local
  (`rust/src/request/admission_fairness.rs`; public defaults are 120
  requests/minute per principal and 180,000/minute globally), the token-rate
  limiter is process-local (`rust/src/request/token_rate.rs`), and the raw-body
  budget is a process-local `Mutex` (`rust/src/request/resource_budget.rs`).
  Adding a second node multiplies each bound by the node count unless the bound
  moves to shared state or is explicitly scoped per node.
- Registration, invitation, recovery, and login-failure throttles are in-memory
  maps (`rust/src/registration.rs`, `rust/src/web_session.rs`). Public
  registration is already a four-way fenced unauthenticated surface; in a
  multi-node fleet its per-peer/per-action budget must be shared or the fleet
  multiplies the attacker's allowance.
- Health backoff and model quarantine hydrate durable tables per generation but
  live circuit breakers, live backoff updates, quarantines, and the quota EWMA
  and window reservations are process-local (`rust/src/health/`,
  `rust/src/quota/`, `rust/src/model_router.rs` is advisory affinity).
  Durable writes exist, but another node does not observe them within the
  request window unless there is an invalidation or shared read rule.
- The request lifecycle writes request rows, reservations, budgets, settlement,
  and deliveries inside transactions (`rust/src/coordinator/`,
  `rust/src/user_budget.rs`, `rust/src/instance_budget.rs`,
  `rust/src/billing/`). SQLite's single gate masks caller-side check-then-act
  races; Billing and budget correctness across nodes requires atomic PostgreSQL
  commands, which ADR-0042 contracts and tests.
- `rust/src/task_supervisor.rs` starts per-process background owners for catalog
  refresh, retention cleanup, metrics/security-event flush, SQLite checkpoint and
  automatic backup, update checks, and billing/top-up delivery. Several of those
  are deployment-wide work; running them on every node duplicates requests,
  delivery, cleanup, and refresh. Others are node-local buffers and must remain
  per-node.
- Member personal-upstream self-service writes the node's local configuration
  file and environment file through
  `rust/src/personal_upstream.rs` and
  `rust/src/operations/config_mutation.rs`. It cannot publish to other nodes;
  in a fleet, node A would select an account that nodes B and C do not have.
- `routing-policy-capacity` M003 adds per-provider, per-provider-model, and
  per-account concurrency caps with a bounded local queue and time-based
  overflow, and explicitly keeps cross-process coordination out of that plan.
  Per-node caps multiply across a fleet and can exceed the upstream provider's
  actual capacity.
- Sessions, CSRF state where stored, users, plans, budgets, ledger postings,
  policies, site content, and public offering are database-backed and can be
  shared immediately once PostgreSQL is the backend. File configuration and
  provider credentials are not database-backed; they remain an operator
  deployment concern.

The capacity direction is therefore not "fork a public routing stack." It is to
keep the same eligibility, selector/model routing, coordinator, wire, quota
scoring, and billing implementations and let a deployment choose where the
small coordination state that must be shared lives. Single-process deployments
should keep their fast in-memory behavior; a multi-node public deployment needs
database-backed authoritative coordination over the same PostgreSQL database,
with no extra coordination service if PostgreSQL can supply the required
primitives.

## Decision drivers

- Preserve one shared routing and authorization core for local, single-node
  public, and multi-node public deployments. Profile and cluster mode may select
  coordination implementations; they must not fork routing behavior.
- Keep SQLite local/on-premise single-process and unchanged; multi-instance mode
  requires operator-public profile and PostgreSQL.
- Keep the deployment dependency set small. PostgreSQL already stores durable
  state; use its transactions, constraints, advisory locks, and database clock
  for coordination rather than introducing another stateful service without
  evidence.
- Make safety limits deployment-wide when their purpose is security, fairness,
  or capacity; keep per-node physical limits per node and label them.
- Do not cache or lease money or authorization. Monetary, budget, ledger, plan,
  and settlement state remains strictly transactional in the database.
- Fail closed on database outage, lost lease, unsupported configuration, and
  configuration/schema mismatch. Never fall back to local SQLite or stale
  capacity.
- No runtime flavour or transport ceiling change is authorized here; any later
  change still needs a separate accepted decision after `public-production` M009 qualification and
  comparison under ADR-0039 and ADR-0040.
- Ingress, TLS termination, load balancing, WAF/CDN, PostgreSQL HA, and
  backups remain operator-owned (ADR-0013 decision 6).
- Member personal-upstream self-service must not become a node-local mutation
  in a fleet; operator-provisioned accounts across all nodes remain supported.

## Considered options

### Option A - shared PostgreSQL coordination behind narrow ports, explicit multi mode

Add an explicit `[cluster].mode = "single" | "multi"` selector, default
`single`. In `multi` mode, every node shares one PostgreSQL database and
serves behind an operator-owned load balancer. The unchanged routing,
eligibility, coordinator, wire, billing, and quota scoring core consumes narrow
coordination ports: admission fairness, token rate, request/body limits,
registration/login throttles, concurrency/capacity permits, health/quota
visibility, background-task leadership, and node leases. Single mode uses the
existing in-memory implementations; multi mode injects PostgreSQL-backed
implementations using database time, atomic updates, unique constraints, and
expiring leases. No new service is introduced.

Benefits: one core implementation; single-node behavior unchanged; fleet-wide
rate limits, caps, throttles, and task leadership become authoritative; crash
recovery is bounded by database-time leases; operator already owns a PostgreSQL
deployment for public state.

Costs: shared coordination adds database work on the request path; every
process-local stateful component must be inventoried and ported; lease behavior
and failure-detector limits must be specified and tested; PostgreSQL becomes a
shared availability dependency.

### Option B - sticky sessions and per-node SQLite shards

Route each user to one node's SQLite file based on cookie or hashing and let
each node run independently.

Benefits: reuses current SQLite behavior. Costs: budgets, instance caps, global
rate limits, provider capacity, and settlement are deployment-level facts that
sharding by user does not coordinate; a user moving nodes or a node dying
breaks balance and settlement consistency; public session cookies would need
complex routing; upstream provider capacity is shared across users on all
nodes. Rejected as a correctness failure.

### Option C - shared SQLite on a network filesystem

Place one SQLite database on NFS/SMB and point multiple nodes at it.

Benefits: no PostgreSQL service. Costs: SQLite network-filesystem locking is
unsafe or poorly supported, the single writer remains a bottleneck, and crash
locking semantics are not a concurrency solution. Rejected.

### Option D - add Redis/Valkey or another coordination service

Put rate limits, leases, capacity permits, and task locks in a separate
key-value store, leaving durable data in PostgreSQL.

Benefits: fast ephemeral coordination primitives. Costs: a second stateful
service with its own availability, persistence, credentials, and failure modes;
limit and capacity state could diverge from database truth; security throttles
and task leadership would require split-transaction reasoning. This may be
reconsidered only with evidence that PostgreSQL coordination cannot meet a
measured need, under a new decision record. Rejected for now.

### Option E - active-passive single node

Keep one active EggPool node and use failover for availability.

Benefits: no shared coordination changes. Costs: does not scale concurrency
beyond one process and leaves the per-node ceiling as the fleet ceiling. Not an
answer to the concurrency goal.

## Decision

Adopt Option A.

**1. Explicit mode and hard preconditions.** Add a restart-required
`[cluster].mode` with values `single` (default) and `multi`. `multi`
requires an operator-public deployment profile, the PostgreSQL backend from
ADR-0042, and a shared database reachable by every node. Any other combination
fails startup with a typed error naming the unmet requirement. `single`
preserves today's single-process behavior, including all in-memory limiters,
single-node SQLite, and single-node PostgreSQL. No static node list is added;
each process derives a node identity for diagnostics and leases, and an operator
adds/removes nodes behind the load balancer.

**2. One shared core, selectable coordination ports.** Routing selection,
eligibility, model routing, coordinator execution and finalization, wire
codecs, billing calculations, quota scoring, and authorization remain one set of
implementations. Process-local coordination state becomes a small set of ports
with a local single-node implementation and a PostgreSQL shared implementation.
The public port boundary covers at least:

- admission fairness (per-principal, global, and member-tier request/token
  limits), token-rate limiting, and shared request concurrency ceilings;
- the per-principal retained raw-body budget, while the per-node aggregate
  memory guard remains a node-local physical limit and both are reported
  distinctly;
- registration, invitation, recovery, sign-in, and login-failure throttles;
- provider, provider-model, and account concurrency permits for the
  `routing-policy-capacity` M003 caps, plus the member-profile concurrency
  ceiling;
- health backoff/quarantine visibility and quota window/reservation state;
- background-task leadership and node leases.

Single-node mode keeps today's in-memory implementations and their zero
cross-request database cost. Multi mode uses the shared implementations for all
limits whose purpose is a deployment-wide security, fairness, or capacity
bound. Every such limit is either authoritative across the fleet or explicitly
documented as per-node; no safety limit silently multiplies with node count.

**3. Strict versus leased state.** Shared durable domain state stays strictly
transactional in PostgreSQL: member budgets and holds, instance budgets,
prepaid balance and plan allowances, ledger postings, settlement, plan periods,
credit replay, top-up consent/delivery state, sessions, policies, and grants
use ADR-0042's atomic operations and unique constraints. No lease, local cache,
or stale read may decide a monetary debit, credit, refund, or settlement.

Coordination state may use database-time leases where bounded eventual
consistency is acceptable:

- Shared rate/fairness buckets update atomically in the database and use the
  database clock. A node may reserve a bounded batch of tokens only if the
  invariant "fleet-wide consumed plus reserved never exceeds the configured
  limit" holds and unused reservations expire; per-principal limits may use
  fine-grained updates. Denial behavior and public error shapes stay as shipped.
- Provider/account/model and member concurrency caps acquire a lease-backed
  permit before upstream submission and release it on completion, cancellation,
  or failure. Permits are associated with a node lease with a fencing epoch.
  A node that loses its lease stops new admissions until it renews and
  revalidates; existing admitted streams may drain while the node reconnects.
  Lease expiry releases capacity after a crash; during a database partition a
  paused or partitioned node may still drain already-admitted streams while
  replacement permits are acquired, so permit bounds are exact under normal
  operation and crash recovery and bounded-overlap under partition. This
  availability trade-off is documented, not hidden.
- Health/quarantine/backoff and quota windows use a shared durable revision
  view: a node observes committed changes within a bounded refresh interval and
  on routing generation boundaries, and hard quota/concurrency limits use
  atomic reservations rather than relying on a stale advisory cache. Advisory
  scoring caches are node-local and may be stale only within that declared
  refresh bound.

All shared coordination tables use database time and are declared in ADR-0042's
schema manifest. Tables needed only for multi-instance coordination may be
PostgreSQL-only; single-node SQLite schema stays unchanged.

**4. Background-task ownership.** Each supervised task is classified as
deployment-wide or node-local. Deployment-wide tasks (at minimum catalog
refresh, retention/cleanup and stale-request/period reconciliation that is not
triggered by a live request, update checks, billing/top-up delivery, and other
singleton maintenance) run only under a PostgreSQL leader lease with a fencing
epoch; the lease is renewed while active and expires after node loss so another
node can take over. Their writes are idempotent or fenced so a paused old leader
cannot commit a duplicate effect. Node-local work (HTTP serving, provider pools,
health observation, metrics and security-event buffers, node diagnostics) runs
on every node; local buffers flush to shared tables with unique event identity
so no event is lost or double-counted. SQLite checkpoint and automatic backup
tasks are not scheduled under PostgreSQL. The qualification evidence and
operator documentation list the classification for every task kind.

**5. Personal upstreams and local configuration.** In `multi` mode, member
personal-upstream add/remove and every path that mutates the node's local
config or environment file are refused with a typed refusal and explanatory
operator/member documentation; no request mutates a node-local file. Operator
provisioning can still configure accounts and secrets identically on every node.
File configuration and secret material are not distributed by EggPool; all
nodes must receive equivalent operator-public domain configuration and secrets
through the operator's deployment mechanism. Database-backed operator state is
shared immediately. Rolling configuration changes are operator-orchestrated and
may temporarily run mixed config generations; nothing in this decision promises
a distributed config bus.

**6. Request and node lifecycle.** Ordinary HTTP requests and member/admin pages
need no sticky sessions: session state, CSRF material, policies, and operator
state live in the shared database, and operator-public base URLs are already
declared. An SSE/inference stream is bound to the node that admitted it for its
lifetime; there is no cross-node stream forwarding or take-over. Node failure
aborts its in-flight client connections. Its capacity permits and task leases
expire; reconciliation finalizes or releases durable pending state idempotently
so no reservation or settlement is lost. Settlement and finalization must be
idempotent per request and posting, and a restarted or surviving node's
reconciliation must not double-post. Database unavailability fails new
admissions and new mutations closed; no node serves from a local SQLite fallback.
Existing streaming requests may drain or fail according to their transport and
finalization semantics, with settlement retried durably rather than dropped.

**7. Capacity and runtime unchanged.** Each node keeps the shipped
`current_thread` runtime and 1,024/1,024 transport ceilings until a separate
accepted decision changes them. Multi-instance capacity is `nodes x per-node`
only as an operational upper bound, not a promised serving envelope; shared
database work and upstream provider capacity are real limits. The operator must
size upstream provider fan-in and account quotas for the whole fleet, and the
shared per-account/provider caps exist to prevent the fleet from exceeding them.
The unchanged provider fan-in prerequisite remains a per-node check until `public-production` M009
evidence defines fleet sizing; it is not multiplied automatically. Multi-node
qualification is owned by `public-production` M009.

**8. Operator-owned dependencies.** PostgreSQL high availability, backups,
point-in-time recovery, TLS to the database, and load-balancer/ingress policy are
operator responsibilities. EggPool documents topology expectations and exposes
secret-free startup/health diagnostics (cluster mode, node identity, schema
version, lease ownership, database reachability) without adding a new public
route or leaking credentials.

## Consequences

### Positive

- Public concurrency can grow by adding nodes without forking routing logic or
  duplicating domain implementations.
- Fleet-wide rate limits, abuse throttles, budgets, ledger/settlement, provider
  caps, and background work have authoritative shared semantics.
- Local SQLite and single-node deployments stay simple and unchanged.
- Coordination uses the same PostgreSQL deployment already required for shared
  state; no new stateful service is introduced.
- Failure recovery is explicit through expiring leases, fencing, and idempotent
  reconciliation.

### Negative

- Shared database load and availability become central to request admission;
  hot counters and coordination queries need measurement and indexing.
- A PostgreSQL outage affects every node; there is no local fallback.
- Lease expiry during partitions has a documented bounded-overlap trade-off for
  capacity permits; strict monetary/authorization state does not use leases.
- Personal-upstream self-service is unavailable in multi mode; operator must
  provision accounts across the fleet.
- The system now has two coordination implementations (local and shared) for the
  same ports, requiring parity tests.

### Neutral or deferred

- No general-purpose multi-tenant hosting, SSO, IAM, cross-region active-active,
  or cross-node streaming failover is introduced.
- No runtime flavour or transport ceiling change is authorized.
- A future coordination service or provider-side quota integration is out of
  scope unless evidence supports a separate decision.
- `single` mode on one PostgreSQL node remains supported and is the easiest
  precursor to validating a fleet.

## Compatibility and migration

- **Config:** `[cluster].mode` is a new restart-required leaf, default
  `single`. `multi` with SQLite, `local`, or `inherit` profile fails
  startup. All new leaves need reload-policy and schema-coverage tests.
- **SQLite/local:** unchanged single-process behavior, schema, backups, and
  qualification. No multi-node SQLite mode exists.
- **Single-node PostgreSQL:** remains a valid deployment; it runs the local
  port implementations and needs no cluster leadership. Moving to multi mode
  uses the same PostgreSQL data plus shared coordination tables applied by the
  migration chain.
- **From multi back to single:** stop extra nodes, drain connections, and run one
  node in single mode on the same PostgreSQL database; lease rows expire or are
  retained for cleanup. Switching to SQLite requires a separate data migration
  feature not provided here.
- **Existing deployments:** no public route, response shape, disclosure,
  billing contract, or payment boundary changes. Existing local databases need
  no rewrite.
- **Configuration and secrets:** operators replicate equivalent domain config
  and secrets to all nodes; the application does not sync them.
- **Data migration:** none between SQLite and PostgreSQL. Fresh public fleets
  start on PostgreSQL.

## Security and reliability implications

- Security throttles and login/registration protections become fleet-wide, not
  per process. Database failure during authentication/admission fails closed.
- Shared rate limits use database time, preventing node clock skew from minting
  quota. Leases carry fencing epochs so a paused node cannot renew or execute
  global work with stale authority.
- Monetary and budget state is never lease-cached; only atomic transactions
  mutate it. Postgres concurrency tests must prove no double-spend, negative
  prepaid balance, duplicate credit, lost settlement, or period double-open.
- Capacity permits can double-count only within the documented partition
  overlap window; the operator-facing docs state this and the `public-production` M009 tests cover
  crash recovery and lease expiry.
- Shared coordination tables and timing behavior must not leak secrets or
  per-user content in logs/metrics.
- A shared PostgreSQL database is a high-value dependency; operator guidance
  covers TLS, least-privilege roles, backups/PITR, failover, pool sizing, and
  migration locking. No fallback to SQLite preserves correctness at the cost of
  availability.
- No new client-controlled input, route, query parameter, or disclosure is
  introduced. Admin/operator state mutations remain CSRF/admin fenced and use
  shared database state.

## Verification

- Multi-process integration harness runs several EggPool processes against one
  PostgreSQL database and proves:
  - concurrent requests across nodes cannot overspend prepaid balance/plan
    allowances, exceed user/instance budgets, duplicate ledger postings or plan
    periods, or replay conflicting credits;
  - fleet-wide admission fairness, token-rate, member-tier, raw-body-per-
    principal, registration/invitation/login-failure throttles, and provider/
    provider-model/account concurrency caps hold across nodes, with node kill
    releasing permits after observable lease expiry using a test clock/boundary
    rather than fixed sleeps;
  - global background tasks have one leader, fail over after lease expiry, and a
    fenced old leader cannot commit duplicate work; node-local flush tasks run on
    every node without duplicate event identity;
  - health/quarantine/backoff and quota visibility propagate within the declared
    bound and hard quota/concurrency limits remain enforced;
  - sessions, CSRF-protected member/admin forms, public pages, and shared
    operator state work when requests alternate nodes; SSE streams remain on
    the admitted node and complete/cancel correctly;
  - member personal-upstream mutation routes refuse in `multi` mode; operator-
    provisioned accounts work on all nodes;
  - database outage fails new admissions/mutations closed without creating or
    using SQLite local state; node failure reconciles pending reservations and
    settlement idempotently.
- Configuration tests reject `multi` with SQLite, `local`, or `inherit`;
  startup diagnostics identify cluster mode/node without secrets; config reload
  classification covers every new leaf.
- Default and `--no-default-features` build/test, strict Clippy, and the full
  tooling suite remain green. Existing SQLite and single-node tests are
  unchanged. `public-production` M009 supplies scale and failure measurements; none of this
  verification authorizes a runtime or transport ceiling change.

## Supersession

This record qualifies ADR-0039's Option C rejection only for an explicitly
configured operator-public `multi` deployment using the shared PostgreSQL
contract of ADR-0042; ADR-0039's capacity-fact principle and evidence gate remain
in force, and shared SQLite scale-out remains rejected. It amends the
specification's multi-node non-goal on acceptance only for that explicit
public-serving mode with shared PostgreSQL; it does not introduce a hosted
multi-tenant service. ADR-0040's runtime and ceiling decision remains unchanged.
ADR-0013 decisions 1, 4, 6, and 7 and ADR-0014's settlement boundary remain in
force.