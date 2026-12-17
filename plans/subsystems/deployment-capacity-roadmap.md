# Deployment Capacity Roadmap

Status: active

Long-term references:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture` (the evidence
  gate: structural concurrency boundaries change only against comparable
  measurements taken under the deployment that motivates the change)
- `plans/000-long-term-specification.md#6-non-goals` (no hosted service, no
  multi-node clustering, no second HTTP or retry owner)
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Related ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (accepted). Decision 6 keeps public ingress operator-owned. Decision 7
  keeps the single SQLite gate, the streaming bridge, the `current_thread`
  runtime, and the routing selection lock behind measurements taken under
  the profile that motivates a change, plus a separate accepted decision.
  M005 resolved storage isolation without moving any of them; M009 ran that
  comparison and closed with a negative outcome, so no runtime flavor and no
  transport ceiling changed (ADR-0040).
- `plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md`
  (accepted) governs the funding-source prediction M002 fuses into one read.
  The fusion preserves its decision; it changes when the read happens, not
  what it decides.
- `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` (accepted)
  resolves M005: Option A retires `database.worker_threads` and the sentence
  that promises a read-only stats/dashboard connection, so the single
  connection, the single gate, and the single worker stand.
- `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md`
  (accepted) sets a conditional principle for public serving concurrency.
  M009 owned the evidence-gated comparison and any justified implementation;
  it ran the comparison and found no justified implementation, so the shipped
  runtime and ceilings remain (ADR-0040); M008 is a diagnostic, not a
  measurement or transport change.

## 1. Purpose and ownership boundary

Two legitimate EggPool deployments need opposite performance defaults. A
local instance fronting a self-hosted or on-prem model needs generous
timeouts, a small upstream pool, and a tolerant admission wait, because the
model is slower than a datacenter API and a cold local model may take
minutes to answer. A public instance fronting datacenter providers needs the
opposite: a wide upstream pool, a short admission wait that fails fast
instead of stalling, fairness between strangers, and a storage path that
keeps up with sustained volume.

Today one set of defaults serves both, and it is deliberately tuned for the
first. That choice is correct for `local` and wrong for a public deployment,
but the deployment profile cannot express it: `local`, `public-invited`, and
`public-paid` describe *exposure and entitlement*, not *intended capacity*.

This subsystem owns the capacity axis:

- The **capacity posture** vocabulary and its resolution, extending the
  single profile authority in `rust/src/deployment.rs`.
- The public posture's **fail-closed capacity prerequisites**, following the
  existing `MissingPrerequisite` pattern that already refuses a public
  profile by naming the missing configuration key.
- The **code-owned admission defaults** a *declared* public posture applies
  where the operator configured none, following the
  `with_operator_public_member_rate_defaults` precedent in
  `rust/src/model_policy.rs`.
- **Unconditional request-path read amplification** reductions in
  `rust/src/server/middleware.rs`, `rust/src/model_policy.rs`,
  `rust/src/routing_policy.rs`, and `rust/src/coordinator/endpoints.rs`.
- **Volume-proportional retention pacing** in `rust/src/db/connection.rs`
  and its supervised task in `rust/src/task_supervisor.rs`.

It must not own, and must not create a second authority for:

- concurrency caps, bounded queues, and time-based overflow —
  `routing-policy-capacity` M003 owns that vocabulary and is already planned;
- open-stream scale measurement and the Q008 harness — `public-deployment`
  M008 owns it;
- SQLite topology, a second connection, or WAL/journal policy — the
  `persistence` roadmap owns the storage contract, and a second connection
  needs a new ADR (M005);
- upstream protocol selection, including HTTP/2 multiplexing — the
  `provider-transport` roadmap owns the transport profile;
- the deployment profile's own prerequisite set, which ships as it is.

## 2. Work classification

### Invariants

- A `local` instance's performance envelope is unchanged: no default, pool
  size, timeout, admission decision, or response status moves because of this
  roadmap. M003 is the one deliberate exception in kind: it changes when
  eligible history is deleted, on every profile, while the retention windows
  and the never-delete rules stay exactly as they are.
- One authority for the vocabulary. Only `rust/src/deployment.rs` parses,
  resolves, or renders the posture; no second module matches its literals.
- A posture is a performance statement, never a permission. It cannot widen
  authentication, authorization, model policy, budget enforcement, or a
  fail-closed read.
- A prerequisite is attached to an **explicit declaration**, never to an
  inherited posture, so upgrading an existing public instance cannot make it
  refuse to start.
- No capacity claim without measurement under the posture that motivates it.
- Diagnostics are secret-free and bounded: a posture names configuration keys
  and counts, never an account, key, or upstream URL.

### Capabilities

- M001: an operator declares `[deployment].capacity = "public"` and the
  instance either reports the resolved posture with the facts that satisfy it,
  or refuses to start naming the configuration key that is missing or short.
- M001: `eggpool check-config` and the startup warning report the resolved
  posture, whether it was declared or inherited, and why a public posture is
  not in effect.

### Infrastructure

- M002: one fused admission read replaces the two policy-revision reads and
  the funding-source read on the hot path, the access state rides with the
  credential read, and no security decision is cached across requests.
- M003: retention becomes deletion-driven under the existing cadence, so a
  sustained-volume instance retires history up to a stated target and reports
  when it cannot keep up.
- M007: the M001–M004 closure evidence is corrected to what was verified, the
  retention index guard reads the shipped statement, and the roadmap records
  the implementation resolutions the four closed milestones carry.
- M011: retention completeness for model-info observations and unusable
  browser sessions.
- M012: pre-publication read consolidation and session-auth read separation.
- M013: process-local per-principal bounds for policy snapshots and token
  buckets.
- M014: physical upstream fan-in accounting in the declared-public
  prerequisite.

### Polish

- Bounded growth diagnostics: the rows one tick retired and the age of the
  oldest retained request are reportable from the operator surface once M003
  lands.

## 3. Non-goals

- Changing the request-body budget, which belongs to `request-admission-wire`
  M013. M009 may consider a posture-scoped transport ceiling and runtime only
  after the evidence and review required by ADR-0013 and ADR-0039.
- Changing the streaming mpsc bridge, the routing selection lock, or the
  single SQLite gate; those remain outside M009.
- Adding an HTTP/2 or multiplexed upstream profile.
- Any multi-node, clustered, or load-balanced deployment model. Scaling out
  today means independent instances with independent identity stores, and
  this roadmap does not change that.
- A capacity **guarantee**. A posture expresses intent and defaults; a
  measured envelope is not an SLA.
- Reopening `public-deployment` M008 or `routing-policy-capacity` M003.

## 4. Current state

The state below is the audit baseline at `9c583f9e`. M002, M003, and M005 each
changed a fact it states; the M007 corrective records the implementation
resolutions that replace the superseded statements in this section and in §5 to
§7, and M005 retired the `worker_threads` leaf and the promise it carried.

The runtime is deliberately single-writer and essentially single-core, and
four measured facts bound it:

- The process runs Tokio's `current_thread` runtime (`rust/src/main.rs`), and
  `[server].threads` is retained for compatibility only
  (`rust/src/config.rs::ServerConfig`).
- Downstream transport admits at most 1024 connections and 1024 in-flight
  requests and drops above that (`rust/src/server/mod.rs`,
  `eggserve_runtime_config`).
- One SQLite connection sits behind one semaphore gate with one worker
  (`rust/src/db/connection.rs`), so reads and writes from inference, the
  console, the public site, public statistics, and maintenance share one
  serialization point.
- Direct accounts of a provider share its direct client; an account with a
  resolved proxy uses its own client. Each client has the provider-configured
  connection cap and pool timeout. HTTP/1.1 requests consume connections;
  the prerequisite accounting is not a physical-connection count
  (`rust/src/providers/client_pool.rs`).

On the hot path a managed inference request takes two gate acquisitions before
publication instead of the four always-on reads plus the optional funding
read: one credential acquisition that carries the access state together with
the personal credential (`rust/src/identity.rs::access_state_and_principal`),
and one admission acquisition that carries the member-policy revision, the
routing-policy revision, and the funding-source facts the request already
reads (`rust/src/request/admission_facts.rs`). The publication and finalization
transactions follow. Two reads and two writes per request, serialized through
the one gate.

The committed evidence is:

- `plans/closure/on-prem-concurrency-performance/002-status.md`: 36.5 to
  341.3 req/s across the nine-cell ordinary-server matrix, p95 59–88 ms,
  44–46 MiB peak RSS, and a 60-request gate-wait diagnostic at p50/p95/max
  0/1/1 µs. Throughput is flat between 8 and 16 client workers while p95
  rises, which is the shape of a serialized bottleneck; the diagnostic is
  too small to say whether the reactor or the storage worker owns it.
- `plans/closure/on-prem-concurrency-performance/001-status.md`: four-way
  p95 8,579 ms on microSD versus 10 ms with the database on tmpfs, and
  3,331–4,944 ms versus 4 ms when only the SQLite files move.
- `plans/closure/persistence/004-status.md`, `007-pi5-qualification.md`, and
  `008-status.md`: checkpoint retunes, a dedicated checkpointer, and
  PERSIST/EXTRA were each rejected on physical evidence. The single
  gate/worker and WAL/NORMAL remain the production contract.

Two smaller facts belong to this audit and are recorded here rather than
silently fixed:

- `[database].worker_threads` is parsed, validated, restart-required
  (`rust/src/config_reload_policy.rs`), and documented in
  `rust/config.example.toml` as opting into "a separate read-only
  stats/dashboard connection". No runtime code reads it, and
  `DatabaseConfig::from(&config::DatabaseConfig)` does not carry it, so the
  documented isolation does not exist. Removing that promise, or implementing
  it, was a storage-topology decision (M005), and M005 retired the leaf and the
  promise; this bullet describes the baseline at `9c583f9e`.
- Retention runs once a day with a bounded batch budget
  (`[metrics].cleanup_interval_s` default 86,400; `[maintenance]` 500 rows per
  batch and 4 batches per tick), while each request writes a request row, an
  attempt row, a reservation row, and a routing-decision row. The budget
  retires at most 500 rows per table per batch, so a day of sustained traffic
  outgrows it and the day window that public statistics scans grows with it
  (M003).

## 5. Target architecture

**One resolution, projected once.** `Config::validate` resolves the
deployment profile through `DeploymentConfig::resolve` today and, in the same
place, a `ResolvedCapacity { posture, declaration }`, where `declaration` is a
`CapacityDeclaration` of `Inherited` or `Declared`. The value is stored on the
resolved configuration and projected onto `ServerState` and the generation,
exactly as the deployment profile is. Validation, `eggpool check-config`, and generation
construction keep calling the same function, so a value that loads cannot be
rejected later for a different reason.

**Three-valued declaration, two-valued behavior.** The leaf is
`[deployment].capacity = "inherit" | "local" | "public"`, default
`inherit`. Behavior has two states (`Local`, `Public`); declaration is a
separate fact (`Inherited`, `Declared`). `inherit` derives the posture from
the deployment profile and never triggers a prerequisite or a new code-owned
default. Only an explicit `public` does both. Consequences:

| Value | Posture | Prerequisites | Public code-owned defaults | Effect on an existing instance |
|---|---|---|---|---|
| `local` | Local | none | none | none |
| `inherit` (default) | from profile | none | none | none |
| `public` | Public | checked, fail closed | applied where unset | only after the operator opts in |

**Prerequisites name keys, never accounts.** A declared public posture
requires: a prerequisite accounting figure of at least 64, computed as enabled
accounts times the configured connection cap for one provider (not a count of
reachable physical connections), an admission wait
(`pool_timeout_s`) of at most 10 seconds on every enabled provider, and at
least one declared admission rate (`[admission_fairness].requests_per_minute_per_principal`
or `.global_requests_per_minute`). Each refusal names the exact key through a capacity-specific variant -
`DeploymentProfileError::MissingCapacityPrerequisite`, and
`DeploymentProfileError::UnknownCapacity` for an unrecognised value - so the
refusal reads `capacity posture "public" requires ...` and never points at the
deployment profile that was not at fault.

**Unconditional work does not wait for the posture.** Read fusion and
retention pacing are correct on every instance, so they land as their own
milestones and apply to `local` too.

### Implementation resolutions (M001–M004)

The four closed milestones each shipped a design that differs from the one
this roadmap originally described. The resolutions below state what shipped;
they correct the roadmap, and they do not reopen a milestone, authorize a new
design, or change a closure disposition.

- **M001 — refusal vocabulary and declaration field.** A capacity refusal
  does not reuse `DeploymentProfileError::MissingPrerequisite`: that variant
  renders a deployment profile that was never at fault. The shipped refusal
  vocabulary is `DeploymentProfileError::MissingCapacityPrerequisite` and
  `DeploymentProfileError::UnknownCapacity`, and the resolved value carries the
  posture and a `CapacityDeclaration` (`Inherited` or `Declared`) as two
  separate facts rather than a `declared` field.
- **M002 — the access-state split.** The access state rides with the personal
  credential in one credential acquisition, because `authenticate` must know
  the access state before it can decide whether a presented credential may be
  verified at all. The admission acquisition carries the member-policy
  revision, the routing-policy revision, and the funding-source facts. The
  acquisition count is two either way, and the legacy predicate stays a
  caller-supplied closure so the identity module never learns which access
  state means legacy.
- **M003 — the batch limit, the ordering, and the never-delete guarantee.**
  The configured batch count stays a floor and the row target raises it, so a
  target larger than one pass stays reachable; the time budget is the real
  bound. The request delete orders by `started_at, id`, not by `id`, so the
  selection is an indexed range over `idx_requests_started` rather than a full
  scan. The never-delete guarantee is the one the code provides: a pending
  request and the active reservation it holds both survive a tick, a terminal
  request and its settled reservation may be retired together, and a consumed
  registration row is never selected.
- **M004 — the interface discharge and the rate-ceiling move.** The public
  admission default reuses the instance's existing short-window limiter and
  the same refusal, so the `routing-policy-capacity` M003 overflow vocabulary
  was not needed and no second limiter or second refusal vocabulary was
  created. The instance-wide admission rate's configurable ceiling moved from
  60,000 to 600,000 requests per minute so the code-owned default of 180,000
  is expressible by an operator and excludable by one; the per-principal
  ceiling stays at 60,000.

## 6. Dependency graph

| Edge | Kind | Meaning |
|---|---|---|
| `public-deployment` M001 → M001 | hard | The profile authority this axis extends exists and is closed. |
| `routing-policy-capacity` M003 → M004 | interface (discharged) | The public admission default reuses the instance's existing short-window limiter and names the same scope, so no second refusal vocabulary was created and that milestone's overflow vocabulary was not needed; see the implementation resolutions. |
| `public-deployment` M008 → M006 | hard | Measurement reuses its harness and cannot precede it. |
| M001 → M004 | hard | A declared posture must exist before code-owned defaults can key off it. |
| M001–M004 → M007 | hard | The evidence and the roadmap statements being corrected belong to those records; the corrective cannot precede their closure. |
| new ADR → M005 | hard (discharged) | Storage read isolation is a topology decision; ADR-0038 is accepted and M005 is closed. |
| M001 → M006 | soft | Qualification cells are labelled by posture, so measurement is clearer once M001 lands. |
| M002, M003 | none | Independent of every other milestone. |
| M001 → M008 | hard | A declared posture is the only condition under which the diagnostic states anything. |
| `public-deployment` M008 → M008 | soft | The diagnostic is assumption-based and does not depend on hardware. |
| `public-deployment` M008 → M009 | hard (partially discharged) | The controlled candidate comparison needed the existing-runtime baseline and representative hardware. M008 is still `blocked` on representative hardware, so M009 collected its own comparable labeled baseline under an explicitly declared public posture; the comparison ran on a virtualised Linux guest, which is why no public envelope is published. |
| ADR-0039 → M009 | hard (discharged) | The decision accepts the principle while retaining the measurement gate. |

## 7. Milestones

### Milestone 1 — Capacity posture vocabulary, public prerequisites, and diagnostics

Class: capability

Objective: an operator can declare a capacity posture, and a declared public
posture is accepted only when the fan-in, admission wait, and fairness facts
it depends on are declared.

Dependencies: `public-deployment` M001 (hard, closed).

Deliverable boundary: `[deployment].capacity` with three accepted values;
`ResolvedCapacity` on the resolved configuration; the prerequisite set; the
`check-config` line and the startup warning; a template update. No request-path
behavior changes in this milestone.

User or operator value: the posture is visible and truthful, and a public
instance cannot silently run the local envelope while claiming public
capacity.

Exit conditions: the vocabulary has one owner; `local` and `inherit` are
byte-identical in behavior to today; a declared public posture with default
pool settings refuses to start naming the key; the diagnostic distinguishes
declared from inherited.

Deferred work: any posture-dependent default that changes a request decision.

### Milestone 2 — One fused admission read

Class: infrastructure

Objective: the managed hot path acquires the gate once for its admission
facts instead of four times, without caching a security decision.

Dependencies: none hard; interface on the ambient admission context in
`rust/src/coordinator/`.

Deliverable boundary: two gate acquisitions - one credential acquisition
carrying the access state and the personal credential, and one admission
acquisition carrying the model-policy revision, the routing-policy revision, and
the funding-source facts the request already reads; consumers take them from
one owned value for the life of the request.

User or operator value: less serialized work per request at no change in
authorization semantics.

Exit conditions: a focused test shows one admission read per managed request
and no change to any denial, budget, or policy outcome.

Deferred work: credential-verification caching, which needs a durable
revocation revision and a separate decision.

### Milestone 3 — Volume-proportional retention

Class: infrastructure

Objective: retention retires history up to a stated row target under the
existing cadence, and reports when that target cannot keep up with the
volume the instance produces.

Dependencies: none.

Deliverable boundary: a deletion target per tick instead of a fixed batch
count, sourced from the existing `[metrics].cleanup_max_rows_per_pass`, and a
bounded growth diagnostic that never counts the whole table. No schema change:
`idx_requests_started` already exists.

User or operator value: an instance running for months keeps a bounded
request history and a day window that stays cheap to scan.

Exit conditions: a synthetic high-volume run retires at least the inserted
volume, converges, and never selects a pending request, an active reservation,
or a consumed registration row.

Deferred work: any archival or export path.

### Milestone 4 — Public code-owned admission defaults

Class: capability

Objective: a declared public posture applies a code-owned fairness default
where the operator configured none, so one caller cannot consume the instance.

Dependencies: M001 (hard); `routing-policy-capacity` M003 (interface).

Deliverable boundary: default per-principal and global short-window rates for
a declared public posture, resolved once per request beside the member rate
tier, stated in the console and in a secret-free startup notice. An explicit
operator value always wins; `local` and `inherit` are unchanged.

User or operator value: fairness between strangers exists without the
operator having to discover four configuration keys.

Exit conditions: the default is applied only on a declared public posture;
the console states it; a configured value is never overridden.

Deferred work: overflow and queue semantics, which stay with
`routing-policy-capacity` M003.

### Milestone 5 — Storage read isolation, or the removal of its promise

Class: infrastructure

Objective: resolve the contradiction between the documented read-only
stats/dashboard connection and the single-gate contract, one way or the other.

Dependencies: a new accepted ADR (hard), now discharged. The accepted
decision is `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md`,
which selects Option A: the leaf leaves the configuration surface, the
promise that describes it leaves the operator documents, and the loader
tolerates the retired key for one release.

Deliverable boundary: either a second read-only connection with its own
ownership, fence, and qualification, or the removal of `worker_threads` and
the sentence that promises it. This milestone may not be implemented before
that decision.

User or operator value: the configuration stops promising isolation it does
not provide.

Exit conditions: the accepted decision is implemented as written and the
`persistence` roadmap records the outcome.

Deferred work: none.

### Milestone 6 — Posture-labelled capacity qualification

Class: polish

Objective: the measured envelope is reported per capacity posture, on
hardware that can represent a public deployment.

Dependencies: `public-deployment` M008 (hard, blocked on hardware); M001 (soft).

Deliverable boundary: posture-labelled cells in the existing qualification
report, generated by the existing harness. No new runner.

User or operator value: a public operator can read what a public posture
actually carried.

Exit conditions: at least one cell per posture on representative hardware,
with the client-concurrency ceiling stated and no SLA language.

Deferred work: any envelope claim beyond the measured cells.

### Milestone 7 — Closure evidence and roadmap reconciliation (corrective)

Class: infrastructure

Objective: make the four closed milestones' records state exactly what their
evidence shows, and make this roadmap state the design the four milestones
shipped.

Dependencies: M001–M004 (hard, closed).

Deliverable boundary: the two closure-record matrix cells corrected to the
evidence they carry; one per-denial outcome-equivalence test; one
pending-request-with-active-reservation test; a retention index guard that
reads the shipped statement; the M001/M002 ignored-test counts and the M004
command list corrected; one `Implementation resolutions (M001–M004)` block in
this roadmap; and one tooling guard. No production behavior changes.

User or operator value: a reviewer or operator reads the evidence the code
actually supports, and the roadmap's design statements match the shipped
runtime.

Exit conditions: every corrected cell is supported by a cited test or a cited
code path; the roadmap's resolutions name the shipped design; no production
behavior moved; the full serial matrix passes.

Deferred work: none.

### Milestone 8 — Declared envelope concurrency diagnostics

Class: polish

Objective: show an assumption-labeled rate-to-concurrency estimate alongside
the prerequisite accounting figure, without presenting either as measured
or guaranteed physical capacity.

Dependencies: M001 (hard, closed); `public-deployment` M008 (soft).

Deliverable boundary: a public-only, secret-free diagnostic in check-config
and the startup notice, with an explicit assumption and correctly qualified
fan-in accounting; documentation and guards. No new refusal, configuration
leaf, transport limit or runtime change.

Exit conditions: the diagnostic uses the effective rate and states its
assumption and limits; `local` and `inherit` remain unchanged.

Deferred work: runtime and transport concurrency — M009, which ran the
comparison and closed with a negative outcome (ADR-0040), so nothing shipped;
raw-body accounting — `request-admission-wire` M013.

### Milestone 9 — Evidence-gated public serving concurrency

Class: capability

Objective: compare an isolated candidate against the existing runtime under
a declared public capacity posture, and ship a narrowly justified change only
after comparable evidence and review.

Dependencies: `public-deployment` M008 (hard, blocked on representative
hardware); accepted ADR-0039 (hard, discharged). A posture-labeled baseline
and reviewed candidate evidence are required before any production change.

Deliverable boundary: the controlled comparison, security and lifecycle
review, and, only if supported, a single coherent public runtime/transport
projection. The SQLite gate, streaming bridge, routing lock and local/inherit
behavior remain unchanged.

Exit conditions: reproducible qualified comparison, explicit go/no-go, and,
if shipped, matching production evidence and full compatibility checks. A
negative outcome must not be represented as a shipped capability.

Implementation resolution: the comparison was run under an explicitly
declared public posture, with a posture-labeled baseline collected by the
milestone because `public-deployment` M008 is still blocked, and the evidence
supports no runtime flavor and no ceiling change. Nothing shipped, the
prototyped implementation was reverted, and the outcome is recorded in
`plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` and
`plans/closure/deployment-capacity/009-status.md`. The constraint the
experiment identified is the provider fan-in, not the transport ceiling: the
paced-stream fixture's own observed peak stayed at or below 34 active
streams against a 32-connection fan-in, and the shipped ceilings refused
nothing. The runner's stabilization window is 3.0 seconds; the `diag` cells
tested whether a 30-second window changed the outcome, and the runner never
applied one.

Deferred work: caps and queueing remain `routing-policy-capacity` M003.

### Milestone 10 — M009 evidence claims and record corrections

Class: infrastructure

Objective: the M009 evidence index, its closure record, the M008 closure
record, and the M008 operator document state exactly what the retained reports
and the shipped runner contain, and the runner records the stabilization
window and the declared posture those claims need.

Dependencies: M008 and M009 (hard, closed). `public-deployment` M008 stays
blocked and is not touched; it is no dependency of this corrective.

Deliverable boundary: eight corrections in the M009 record, the evidence
index, the M008 record, and `docs/deployment.md`; a
`--stabilization-seconds` flag with its unchanged default, the window and the
posture stamped on every report the runner writes, and the counter's source
documented; the M008 record held to the citation guard with symbol anchors;
one record-claim guard; the M009 resolution sentence, row 10, and the registry
rows. No request-path, runtime, transport, storage, or configuration change.

User or operator value: a reviewer or operator reads the evidence the code
actually supports, and the next run can record the window and the posture the
current claims assume.

Exit conditions: every corrected sentence is supported by the report or the
code it cites; the runner records the window and the posture; the guards fail
on the old sentences and on a stale citation, and pass on the corrected
records; the full serial matrix passes.

Implementation resolution: every work package is implemented and the change
set is committed as `8a5c901a`. The runner offers
`--stabilization-seconds` with its unchanged 3.0-second default, stamps the
window it used on a completed benchmark report, and records the window and
the declared posture on a failed cell. The M009 record, its evidence index, the M008
record, and `docs/deployment.md` carry the eight corrections. The M008 record
joins the citation guard with two symbol anchors, and a record-claim guard
holds the corrected sentences. The corrective is recorded through
`plans/closure/deployment-capacity/010-status.md`. No request-path, runtime,
transport, storage, or configuration behavior changed.

Deferred work: re-running the `diag` cells and the local paced-stream
controls, which needs representative hardware; and the convergence-failure
attribution, which belongs to the request-lifecycle owners.

### Milestone 11 — Retention completeness for model-info observations and browser sessions

Class: infrastructure

Objective: the retention tick retires model-info observation rows after the
configured observation TTL and retires browser-session rows that can no
longer authenticate, under the existing bounded row-target, batch, and
time-budget contract.

Dependencies: none hard. M003 is closed and established the target-driven
tick, bounded deletion loop, and report.

Deliverable boundary: a unit-explicit observation window wired from the
existing `[model_info].known_ttl_s` seconds value (default 86,400) rather
than formatted as days; bounded `web_sessions` deletion limited to revoked,
expired, or idle-past-the-validity-window rows; one shared session idle
constant used by authentication and retention; an optional append-only
index-only migration if query-plan evidence shows a scan; tests and operator
documentation. No new configuration leaf, session-policy change, storage
topology change, or change to the existing never-delete guarantees.

User or operator value: a long-running public instance keeps observation
history and unusable browser sessions bounded instead of accumulating them
for the life of the database, and the retention report counts them truthfully.

Exit conditions: a two-day-old observation at default configuration retires
while a fresh one survives; a valid session survives and revoked, expired,
and 12-hour-idle sessions retire; pending requests, active reservations, and
consumed pending registrations are still never deleted; query plans are
recorded; full matrix passes.

Deferred work: archival or export paths, per-table retention knobs, session
audit history, and any table or column schema change.

### Milestone 12 — Pre-publication read consolidation and session-auth read separation

Class: infrastructure

Objective: a managed inference request reaches admission with one
pre-publication SQLite gate acquisition instead of two; browser-session
authentication performs a read-only acquisition unless its 15-minute
`last_used_at` refresh is due; and a provable global rate refusal executes no
admission-fact statement. Every authentication outcome, refusal status,
scope header, retry value, policy decision, and budget outcome stays the
same.

Dependencies: none hard. M002 is closed and reduced the admission facts to
one acquisition while keeping each owner's statement.

Deliverable boundary: one acquisition resolving access state, optional
personal-credential verification, and — for a verified principal on an
inference path with a generation lease — the admission facts, carried as a
request-local extension and reused only for a matching generation with
fallback re-read; a session authentication split into a read call plus a
separate conditional update when the 15-minute threshold is due; a
non-consuming global-refusal certification beside `admit_at` that shares its
bucket arithmetic and header emission and never bypasses credential
verification; truthful one-per-acquisition read counting; equivalence tests
and request-path architecture documentation. No caching of any security
decision, no new refusal vocabulary, no schema, leaf, or session-policy
change.

User or operator value: fewer serialized gate acquisitions on the hot managed
request path and no write transaction on every browser-session request, at
unchanged authorization, fairness, and budget behavior.

Exit conditions: the managed inference fixture shows one pre-publication read
acquisition instead of two; browser sessions with fresh timestamps perform no
write transaction and the 15-minute refresh still works; every matrix case
produces the same status, body, scope header, retry value, policy result, and
budget result; a certified refusal matches `admit_at` and consumes no token;
full matrix passes.

Deferred work: caching credential verification or access state, a durable
revocation revision, storage read isolation or extra connections, and any
fairness window or refusal redesign.

### Milestone 13 — Process-local per-principal bounds

Class: infrastructure

Objective: process-local per-principal state honours one configured bound:
the model-policy snapshot cache evicts by deterministic recency and is sized
from the live-reloadable `[admission_fairness].max_tracked_principals`, and
the requested-tokens-per-second limiter caps its tracked principals at that
same configured value instead of a hard-coded 4,096.

Dependencies: none hard; the existing validated live-reloadable leaf is the
single bound.

Deliverable boundary: deterministic LRU policy snapshot cache with capacity
injected from the serving generation's configuration; token-rate limiter
bound plumbed from the active fairness configuration through the admission
and publication context so a live reload applies to subsequent requests;
promotion on valid hits, revision matching, and poisoned-cache fallback
preserved; tests and operator documentation of the shared bound. No new
configuration leaf, no persistence or cross-process sharing, and no change to
fairness windows, retry arithmetic, or refusal scopes.

User or operator value: public instances with more than 256 active members
stop evicting hot policy snapshots by arbitrary hash order, and raising or
lowering the documented tracked-principal ceiling bounds token buckets too
rather than silently resetting them at a stale fixed cap.

Exit conditions: LRU capacity/eviction/promotion tests are deterministic;
the policy cache capacity follows the configured bound including live reload;
the token-rate limiter's bound equals the configured value at every request
including after reload; no arbitrary map-order or fixed 4,096 decision cap
remains; decisions are unchanged; full matrix passes.

Deferred work: cross-process or persisted limiter state, adaptive cache sizing,
and new rate-limit windows or refusal vocabulary.

### Milestone 14 — Upstream physical fan-in accounting

Class: infrastructure

Objective: the declared-`public` capacity prerequisite counts the physical
upstream pools the provider transport actually builds: a provider's direct
enabled accounts share one `max_connections` pool, and only an enabled
account whose proxy resolves gets its own `max_connections` pool.

Dependencies: none hard. M001 is closed; the transport and pool shape are
unchanged and need no new decision record.

Deliverable boundary: one pure counting rule in the capacity check that uses
`Config::resolve_account_proxy_url` for each enabled account, counts the
shared direct pool once plus one pool per resolved proxied account, excludes
disabled accounts, and counts unresolved proxies as no proven pool
(fail-closed); parity with `ProviderClientPool::from_config`; updated
prerequisite wording, deployment tests, `capacity_posture` expectations, and
operator documentation. The 64-connection threshold, error variant, transport,
protocol, and `local`/`inherit` behavior are unchanged.

User or operator value: an explicit public declaration can no longer pass on
account-count arithmetic while running on one shared direct connection pool;
the operator receives a truthful refusal naming the key to raise or the
per-account proxy option.

Exit conditions: two direct accounts at 32 are refused and one direct pool at
64 or two proxied pools at 32 are accepted; the prerequisite matches the
client pool topology in tests; diagnostics remain secret-free; `check-config`
and startup agree; the compatibility consequence for previously passing
arithmetic declarations is documented and pinned by a regression test.

Deferred work: changing the threshold, transport or pool sharing design,
adding a grandfather switch, or claiming a measured serving envelope (which
remains under `public-deployment` M008).

## 8. Cross-cutting requirements

**Configuration and reload.** `[deployment].capacity` is restart-required,
exactly like `deployment.profile`. Provider leaves it depends on
(`providers.<id>.max_connections`, `pool_timeout_s`) are already live, so a
reload that would leave a declared public posture unsatisfied must fail
validation rather than publish a generation that contradicts its own
declaration.

**Storage and migration.** M001–M003 add no migration and no table. M002
changes which reads happen, not what is stored. M003 changes pacing only.

**Security and authorization.** No milestone may cache, precompute, or reuse an
authorization, credential, or budget decision beyond the request that read it.
M002 fuses reads inside one request; it does not share them across requests.

**Concurrency, cancellation, and recovery.** The fused admission read is taken
after authentication and before the body is read, holds the gate for one short
call, and is dropped with the request. Retention keeps its existing rule that
no batch may select a pending request, an active reservation, or a consumed
registration row.

**Observability.** The posture appears in `eggpool check-config` and in the
startup warning when a declared public posture is not in effect. M003 adds one
bounded retention projection. No new metric label multiplies cardinality.

**Docs and operations.** `docs/deployment.md` states the posture, its
prerequisites, and the front-proxy expectation. `rust/config.example.toml`
documents the leaf and stops promising the connection that does not exist once
M005 lands.

## 9. Verification strategy

Pure resolution and prerequisite tests as Rust unit tests over `Config`
literals. Router-level tests for the request-path milestone, following
`rust/tests/dashboard_public_model_page.rs` for the harness shape. A database
counting seam behind the existing `test-support` feature for the read-count
assertion, with the `qualification-db-diagnostics` feature as the end-to-end
corroboration where it is available. Retention pacing is a database test with a
synthetic row population and a convergence assertion, not a timing assertion.
Rust suites run serially (`--test-threads=1`). Measurement cells reuse
`scripts/qualification_sbc.py` and are never asserted in CI.

## 10. Risks and decision points

- **Posture sprawl.** A second axis beside the deployment profile is only
  justified if it stays three-valued and one-owned. If review finds the leaf
  is becoming a third configuration authority for the same facts, stop and
  fold it into the profile instead.
- **Prerequisite rigidity.** A declared public posture that refuses to start
  is a deliberate trade. The mitigation is that `inherit` is the default and
  the refusal names the key, never the account.
- **Wrong owner for read isolation.** A second SQLite connection contradicts a
  recorded disposition. M005 exists to force that decision into an ADR instead
  of an implementation plan.
- **Measurement without hardware.** M006 stays blocked until
  `public-deployment` M008 has representative hardware. No local run is
  evidence for a public envelope.
- **Retention is not archival.** M003 deletes; if an operator needs history
  beyond the retention window, that is an export capability this roadmap does
  not provide.

## 11. Completion definition

Every milestone is closed through its own record, `local`'s performance
envelope is proven unchanged (M003's universal retention pacing excepted), a
declared public posture is proven fail-closed and stated in the operator
surface, the fused read is proven not to change any decision, and the
storage read-isolation contradiction is either implemented under an accepted
ADR or removed from the documentation.

## 12. Milestone status

| Milestone | Status | Implementation plan | Closure record | Blockers |
|---|---|---|---|---|
| 1 | closed | `plans/implementation/deployment-capacity/001-capacity-posture-and-public-prerequisites.md` | `plans/closure/deployment-capacity/001-status.md` | None; `public-deployment` M001 is closed. |
| 2 | closed | `plans/implementation/deployment-capacity/002-fused-admission-read.md` | `plans/closure/deployment-capacity/002-status.md` | None. |
| 3 | closed | `plans/implementation/deployment-capacity/003-volume-proportional-retention.md` | `plans/closure/deployment-capacity/003-status.md` | None. |
| 4 | closed | `plans/implementation/deployment-capacity/004-public-code-owned-admission-defaults.md` | `plans/closure/deployment-capacity/004-status.md` | None. |
| 5 | closed | `plans/implementation/deployment-capacity/005-storage-read-isolation-promise-removal.md` | `plans/closure/deployment-capacity/005-status.md` | None. |
| 6 | blocked | — | — | Hard: `public-deployment` M008, itself blocked on representative hardware. |
| 7 | closed | `plans/implementation/deployment-capacity/007-closure-evidence-and-roadmap-reconciliation.md` | `plans/closure/deployment-capacity/007-status.md` | None; M001–M004 are closed. |
| 8 | closed | `plans/implementation/deployment-capacity/008-declared-envelope-concurrency-diagnostics.md` | `plans/closure/deployment-capacity/008-status.md` | None; M001 is closed. |
| 9 | closed | `plans/implementation/deployment-capacity/009-evidence-gated-public-serving-concurrency.md` | `plans/closure/deployment-capacity/009-status.md` | None; the comparison ran and closed with a negative outcome: no runtime flavor and no transport ceiling changed (ADR-0040), and the implementation was reverted. The retained evidence is under `artifacts/qualification/deployment-capacity-m009/`. |
| 10 | closed | `plans/implementation/deployment-capacity/010-m009-evidence-claims-and-record-corrections.md` | `plans/closure/deployment-capacity/010-status.md` | None. Closed through `plans/closure/deployment-capacity/010-status.md`: the record's evidence claims, the runner's window and posture, the M008 citations, and the startup-indent sentence. No production behavior change. |
| 11 | closed | `plans/implementation/deployment-capacity/011-retention-completeness.md` | `plans/closure/deployment-capacity/011-status.md` | None. |
| 12 | closed | `plans/implementation/deployment-capacity/012-pre-publication-gate-acquisitions.md` | `plans/closure/deployment-capacity/012-status.md` | None. |
| 13 | closed | `plans/implementation/deployment-capacity/013-process-local-limiter-and-policy-cache-bounds.md` | `plans/closure/deployment-capacity/013-status.md` | None. |
| 14 | closed | `plans/implementation/deployment-capacity/014-upstream-fan-in-accounting.md` | `plans/closure/deployment-capacity/014-status.md` | None. |
