# ADR-0040: The public-serving concurrency evidence supports no runtime or ceiling change

Status: accepted

Date: 2026-12-13

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#5-performance-posture` (the evidence
  gate that retains the `current_thread` runtime, the single SQLite gate, the
  streaming bridge, and the routing selection lock)
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)

Related decision records:

- `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md`
  (the principle and the evidence gate this decision discharges)
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  decision 7

Affected subsystem roadmaps:

- `plans/subsystems/deployment-capacity-roadmap.md` (milestone 9)
- `plans/subsystems/public-deployment-roadmap.md` (milestone 8; its paced-stream
  baseline ownership)

Evidence: `artifacts/qualification/deployment-capacity-m009/`

Closure record: `plans/closure/deployment-capacity/009-status.md`

## Context

ADR-0039 made the downstream connection ceiling, the in-flight request
ceiling, and the runtime flavour into capacity facts that a declared public
posture may select, and it set the evidence gate that any such selection must
clear. The gate required a comparable candidate evaluation under an
explicitly declared `[deployment].capacity = "public"` posture, on the same
host, workload, provider topology, storage, and procedure as the baseline,
with finite and open-stream results reported separately, the actual transport
and application outcomes at and beyond the observed ceiling recorded together
with the layer that produced them, and a separate accepted implementation
decision before any production change. ADR-0039 also fixed the decision rule:
until the gate is met and a separate implementation decision is accepted, the
production runtime and ceilings remain as shipped, and evidence that does not
support a change means no change.

`deployment-capacity` M009 ran that comparison. The experiment was a 2x2
factorial over the two candidate dimensions, with three repetitions per cell,
interleaved and order-alternated so that host drift affected both arms of
every pair: a control (`current_thread`, ceilings 1024/1024), a four-thread
worker pool at the shipped ceilings, a single-threaded build at 4096/4096,
and a four-thread worker pool at 4096/4096. Each binary carried its
constants as compiled-in values, verified per cell from the server's own
startup line and its thread count. The workload was the paced-stream
fixture under an explicitly declared public posture, with a 32-connection
provider fan-in.

The measured facts are these.

- The transport ceilings were never the binding constraint on the measured
  workload. Client concurrency in these cells is a request concurrency, and
  the server's observed peak open streams never exceeded 34 in any cell at
  any concurrency, because the provider fan-in is 32 upstream connections.
  At client concurrency 1025 the 1024-ceiling control admitted every one of
  the 1,025 requests — the cell transcripts show 2,161 request rows with 7
  to 35 left pending — and no cell at any concurrency records a client-side
  status other than `200`. The transport never refused one.
- The runtime-flavour candidate produced no consistent difference. At
  concurrency 64 it was slightly better on latency and slightly worse on
  throughput; at 256 it was a wash on latency and worse on throughput; at
  1024 it passed fewer repetitions and was worse on latency percentiles.
  The differences sit inside the run-to-run spread of the cells.
- The pre-authentication occupancy probes show that the refusal above the
  ceiling is a silent transport-level close below authentication, never an
  HTTP status, and that the server's accepted-connection count plateaued
  below its own configured ceiling in every build. A higher ceiling bought
  proportionally more pre-authentication occupancy and roughly twice the
  resident memory for no measured workload benefit.
- The measurement host was a virtualised Linux guest, not the reference
  bare-metal host, and the cells that failed at the two highest
  concurrencies failed for a reason that reproduces with a pristine build of
  the repository baseline and is not attributed to any layer.

The evidence therefore does not support a runtime change and does not
support a ceiling change. ADR-0039's decision rule applies: evidence that
does not support a change means no change.

## Decision drivers

- ADR-0039 requires a comparable comparison before any change and states
  that evidence which does not support a change means no change.
- ADR-0013 decision 7 and specification §5 keep structural runtime changes
  behind comparable measurements under the motivating profile; a change that
  the measurements do not justify is not a change the evidence licenses.
- `local` and `inherit` keep their current runtime flavour, transport
  limits, and qualification claims. Any decision must leave them untouched.
- The single SQLite gate, the streaming mpsc bridge, the routing selection
  lock, and the durable budget and generation-lease semantics are not in
  scope and must not move.
- A transport ceiling is reached before authentication. Raising one
  increases pre-authentication exposure and is not abuse protection.
- A negative outcome is qualification evidence. It must be recorded as a
  negative outcome and never represented as a shipped capability.

## Considered options

### Option A - no change

Keep the `current_thread` runtime and the 1024 connection and 1024 in-flight
ceilings for every posture, publish no public serving envelope, and record
the experiment and its negative outcome.

Benefits: no unsupported runtime or ceiling change; the shipped behaviour and
the `local` and `inherit` qualification claims stay intact; the pre-
authentication exposure does not grow. Costs: a declared public instance
still has no published serving envelope, and the upstream fan-in remains the
constraint an operator would have to change to raise concurrency.

### Option B - ship the four-thread worker pool under the declared public posture

Resolve the runtime flavour from the capacity axis and serve a declared
public instance on a four-thread worker pool.

Benefits: a plausible latency improvement at low concurrency. Costs: the
measured difference is inside the run-to-run spread at 64, is a wash at 256,
and is worse at 1024, where the candidate passed fewer repetitions. The
candidate also raised peak resident memory by roughly 8 percent at 64 and
1024, and it would require runtime-lifecycle, cancellation, disconnect, and
generation-retirement qualification that the evidence does not justify
paying for. Rejected.

### Option C - raise the transport ceilings to 4096 under the declared public posture

Resolve the connection and in-flight ceilings from the capacity axis and
raise them for a declared public instance.

Benefits: a larger ceiling for an instance that reaches one. Costs: the
measured workload never approaches the 1024 ceiling, so the change buys no
measured throughput, latency, or stream capacity; the pre-authentication
probe shows the higher ceiling admitting proportionally more unauthenticated
connections and holding them, at roughly twice the resident memory; and
raising a ceiling above authentication is not abuse protection. Rejected.

### Option D - ship both changes together

Resolve runtime flavour and ceilings as one public projection.

Benefits: one restart-bound projection rather than two. Costs: it carries
both rejected changes and their combined pre-authentication exposure, and
the evidence supports neither part. Rejected.

## Decision

Adopt Option A. The evidence does not support a runtime change and does not
support a ceiling change, so no production change is made.

**The decision.** The production runtime and the transport ceilings remain as
shipped: a single-threaded Tokio runtime, 1024 connections, and 1024 in-flight
requests, for every capacity posture. No capacity posture projects a serving
capacity, no configuration leaf is added, and no second configuration
authority is introduced. The candidate builds are disposable and are not
shipped, installed, or referenced by any runtime path.

**What the evidence does establish.** The upstream fan-in, not the transport
ceiling, is what bounds a declared public instance's concurrent open streams
under this workload: the server's observed peak open streams stayed at or
below 34 while the client drove up to 1025 concurrent requests. An operator
who needs more concurrent streams must change the provider's connection
budget or the provider topology, which is the `routing-policy-capacity` and
`provider-transport` domain, not the transport ceiling.

**What the evidence does not establish.** It does not publish a public
serving envelope, a throughput guarantee, a latency guarantee, or an SLA. The
measurement host was a virtualised Linux guest rather than the reference
bare-metal host, and the recorded figures are qualified accordingly.

**The outstanding failure.** The cells that failed at client concurrency
1024 and 1025 failed because admitted requests remained pending with an
active reservation after the run. The failure affects every arm equally and
survives a 30-second stabilization window. A pristine build of the
repository baseline reproduces it: 3 of 3 cells at concurrency 1024 and the
concurrency-1025 cell failed there, while the concurrency-256 cell passed
with no pending request. The failure therefore belongs to the shipped
baseline at the top of the measured range, not to any candidate. It is
recorded as an unresolved finding in the closure record, its cause is not
attributed to any layer here, and it is not in this milestone's scope: M009
does not change durable budget or generation-lease semantics. It needs its
own owner.

**Out of scope of this decision.** The single SQLite gate, the streaming mpsc
bridge, and the routing selection lock are governed by ADR-0013 decision 7 and
are untouched. Per-provider, per-model, and per-account concurrency caps and
bounded queues remain owned by `routing-policy-capacity` M003. Upstream
protocol selection, including HTTP/2 multiplexing, remains owned by the
`provider-transport` roadmap. The provider connection budget that actually
bounds concurrent streams is an operator-visible provider setting, not a
transport ceiling.

## Consequences

### Positive

- No unsupported runtime or transport change reaches production, and the
  `local` and `inherit` postures keep their current behaviour and their
  existing qualification claims.
- The pre-authentication exposure of the shipped instance does not grow:
  the silent close above the connection ceiling stays at the same ceiling,
  and the resident cost of held unauthenticated connections stays where it
  is.
- The bottleneck is named instead of guessed. A future capacity effort knows
  that the provider fan-in is the constraint to work on, and that raising the
  transport ceiling is not.

### Negative

- A declared public instance still has no published serving envelope. The
  evidence bounds the instance by its provider fan-in and says nothing
  stronger.
- `public-deployment` M008 remains blocked on representative hardware. This
  decision does not supply that hardware and does not close that milestone.
- The pending-request convergence failure at the two highest concurrencies is
  still open and still unattributed.

### Neutral or deferred

- The capacity-fact principle in ADR-0039 stands. The facts remain facts;
  this decision simply declines to change them on the present evidence.
- The qualification tooling that produced the comparison survives the
  negative outcome: the declared-public benchmark fixture, the runner's
  `environment.declared_capacity_posture` record, and the tooling tests are
  tooling only and change no runtime behaviour.

## Compatibility and migration

No schema, no migration, no configuration leaf, and no runtime behaviour
change. `deployment.capacity` keeps its vocabulary and its restart-required
classification. The shipped binaries are byte-identical to the baseline in
every respect that a client can observe.

## Security and reliability implications

The transport ceilings are transport-level admission limits and are reached
before authentication. This decision keeps them where they are, so the
measured pre-authentication exposure is unchanged: an unauthenticated client
can still occupy up to the shipped ceiling, and the refusal above it is a
silent close with no HTTP status, at roughly 8 kilobytes of resident memory
per held connection. Nothing in this decision relaxes authentication,
authorization, the rate budgets, the body budget, or the model policy.

The candidate binaries are not shipped and are not reachable from any runtime
path. Their behaviour, including the worker-pool runtime's own cancellation,
disconnect, and generation-retirement semantics, was therefore never a
shipped concern and is not qualified as one here.

## Verification

Before any future runtime or ceiling change is considered:

- Re-run the paired comparison on representative bare-metal hardware under
  an explicitly declared public posture, with the provider fan-in recorded,
  because the fan-in is the constraint this experiment identified.
- Measure a workload that actually reaches the connection and in-flight
  ceilings, or state that the ceilings are not what bounds the instance.
- Report finite requests and concurrent open streams separately, with the
  transport's actual outcome at and beyond the ceiling and the layer that
  produced it.
- Attribute the pending-request convergence failure, or repeat it as a
  pre-existing condition of the shipped baseline.
- Accept a separate implementation decision before any production change.

## Supersession

None. This record discharges the implementation decision ADR-0039 required
before a production change, and it declines the change. ADR-0039, ADR-0013,
and ADR-0038 are unchanged.