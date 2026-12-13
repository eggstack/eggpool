# ADR-0039: Public serving concurrency is a capacity fact

Status: accepted

Date: 2026-12-12

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/000-long-term-specification.md#5-performance-posture` (the evidence gate that retains the `current_thread` runtime, the single SQLite gate, the streaming bridge, and the routing selection lock)
- `plans/000-long-term-specification.md#6-non-goals` (no hosted service, no multi-node clustering)

Affected subsystem roadmaps:

- `plans/subsystems/deployment-capacity-roadmap.md`
- `plans/subsystems/public-deployment-roadmap.md`
- `plans/subsystems/request-admission-wire-roadmap.md`
- `plans/subsystems/routing-policy-capacity-roadmap.md`
- `plans/subsystems/server-transport-roadmap.md` (closed; boundary reference only)

## Context

EggPool's capacity axis states that two legitimate deployments need opposite
performance defaults. `[deployment].capacity` resolves `inherit`, `local`, or
`public`; only an explicitly declared `public` posture checks prerequisites or
applies code-owned defaults. The operator documents state plainly that a
posture is intent, not an envelope.

The review that produced this record, taken at baseline `c5a7b4ed`, found
that the downstream transport ceilings and runtime flavour are unconditional
code-owned values rather than facts resolved from the existing capacity axis:

- `eggserve_runtime_config()` in `rust/src/server/mod.rs` sets
  `.max_connections(1024)` and `.max_in_flight_requests(1024)`. The live server
  is built from this shared construction path.
- `rust/src/main.rs` builds Tokio's `current_thread` runtime. This identifies
  the current runtime configuration; it does not establish that every byte of
  every stream is processed serially or isolate the runtime as a bottleneck.

The concurrent throughput rows in
`plans/closure/on-prem-concurrency-performance/002-status.md` are finite native
Responses requests against a synthetic loopback provider. The 16-concurrency
cell reports 341.3 req/s on one bare-metal i9-9900K host with 16 logical CPUs
and NVMe. The report also contains sequential streaming samples, but those rows
do not measure concurrent open-stream capacity. The 341.3 req/s result is a
host- and workload-specific finite-request observation, not a public-posture
baseline, a stream ceiling, a service guarantee, or a measurement of a
serialized section; no per-request section can be derived from it.

The public-posture fan-in prerequisite and request-rate backstop are not
throughput measurements. `ProviderClientPool` owns a shared immutable
provider/account client topology for a configuration generation. Requests may
share the direct provider client when no account-specific proxy client exists;
there is no source-grounded one-upstream-connection-per-request or
one-connection-per-generation equation. The prerequisite therefore cannot be
converted into a request-throughput or concurrent-generation guarantee.

The open-stream qualification owner is `public-deployment` M008. Its paced
concurrent streaming fixture and expanded worker bound are implemented; the
representative-hardware matrix remains blocked and has not supplied an
open-stream envelope (`plans/closure/public-deployment/008-status.md`).

ADR-0013 decision 7 and specification §5 remain controlling: profile selection
alone does not justify relaxing the single SQLite gate, streaming bridge,
`current_thread` runtime, or routing selection lock. A change needs comparable
measurements under the motivating declared profile and a separate accepted
decision. This ADR defines only a conditional capacity-fact principle and its
evidence gate; it does not authorize a runtime or ceiling change.

## Decision drivers

- ADR-0013 decision 7 and specification §5 keep structural runtime changes
  behind comparable evidence taken under the profile that motivates them.
- `local` and `inherit` retain their current behavior, defaults, and
  qualification claims. A public-profile decision must not silently alter
  them.
- `[deployment].capacity` is the existing, explicit capacity axis. Do not add
  a free-form concurrency setting or infer a serving envelope from admission
  defaults or upstream fan-in.
- Compare a proposed runtime/ceiling with the current baseline under the same
  declared public posture, workload, provider topology, storage, host, and
  measurement procedure; label any controlled differences.
- Do not infer a bottleneck, threshold, or service guarantee from a derived
  average or an unmeasured workload.

## Considered options

### Option A - retain current runtime and transport values

Keep the current `current_thread` runtime and transport ceilings for every
capacity posture, and document that the public posture's admission defaults
do not themselves state a serving envelope.

Benefits: no unsupported runtime or ceiling change; the existing behavior stays
put. Costs: public serving capacity remains unqualified and cannot be described
beyond actual measurements. This is the safe interim choice while M008 is
blocked.

### Option B - capacity facts with a qualification gate

Treat the downstream connection ceiling, in-flight request ceiling, and runtime
flavour as code-owned capacity facts that may be resolved from the existing
`[deployment].capacity` axis in one projection. A declared public posture may
select values only after comparable public-posture experiments establish and
review the candidate; the values and runtime choice remain unresolved here.
`local` and `inherit` retain their current behavior and qualification claims.

Benefits: the existing posture can own these facts without a second operator
configuration surface. Costs: any candidate requires representative public
qualification and review; available finite-request data cannot select values.
Failure mode: treating the principle as permission to deploy a guessed ceiling
or runtime. The evidence gate below explicitly forbids that.

### Option C - scale out behind a load balancer

Run several EggPool instances behind an operator-owned edge and divide traffic
between them.

Benefits: the concurrency ceiling stops being per-process. Costs: budget holds,
prepaid balances, settlement records, reservations, and routing claims all live
in one SQLite database per instance, so two instances would double-spend a
member's balance and diverge on instance budgets. That is a correctness
failure, not a performance trade. It is also an explicit specification
non-goal. Rejected.

## Decision

Adopt Option B as a conditional principle and evidence rule.

**The principle.** The downstream connection ceiling, in-flight request
ceiling, and runtime flavour are capacity facts. They may be resolved from the
existing `[deployment].capacity` axis by one code-owned projection; they are
not free-form operator inputs and do not constitute a serving envelope or
guarantee. No numeric value or runtime choice is selected by this ADR.

**The decision rule.** Until the evidence gate is met and a separate implementation decision is
accepted, the production runtime and ceilings remain as shipped. A later public-specific selection may be considered only from
comparable measurements of the current baseline and proposed candidate under
the same explicitly declared `capacity = public` posture. `local` and `inherit`
behavior, defaults, and qualification claims remain unchanged. Evidence that
does not support a change means no change.

**The evidence gate.** Before any production runtime or ceiling change is implemented or
deployed, all of the following are required. An isolated, non-shipping
prototype may be built solely to collect the comparative evidence:

1. `public-deployment` M008 completes its concurrent open-stream qualification
   on representative hardware under an explicitly declared public capacity
   posture. The measurement must hold and observe response streams through body
   completion or client cancellation; finite requests and open sockets alone do
   not establish streaming capacity.
2. Baseline and proposed runtime/ceiling runs use the same hardware, declared
   capacity posture, workload, provider topology (including the shared direct
   provider client arrangement), storage, and measurement procedure, with any
   intentional difference recorded. Report finite-request and open-stream
   results separately; do not treat the existing finite matrix as a stream
   measurement or as a public-posture baseline.
3. Record the actual transport and application outcomes at and beyond the
   observed ceiling, including which layer produced them. Do not assume or add
   an HTTP status, retry behavior, or service guarantee in advance.
4. Review the qualification evidence and accept a separate implementation
   decision specifying the candidate. `deployment-capacity` M009 owns that
   comparison and remains blocked pending the baseline qualification.

This is a decision gate, not authorization to deploy a runtime or ceiling
change.

**Out of scope of this decision.** The single SQLite gate, streaming mpsc
bridge, and routing selection lock remain governed by ADR-0013 decision 7 and
are not relaxed by this record. Storage topology remains governed by accepted
ADR-0038. Per-provider, per-model, and per-account concurrency caps, bounded
queues, and time-based overflow remain owned by `routing-policy-capacity`
M003. Upstream protocol selection, including HTTP/2 multiplexing, remains
owned by the `provider-transport` roadmap.

## Consequences

### Positive

- Capacity ownership is explicit while the existing `local` posture and its
  qualification claims stay intact.
- A public runtime/ceiling change cannot be inferred from admission policy or
  landed as an unreviewed constant; qualification may also conclude that no
  change is justified.

### Negative

- No public serving envelope or higher ceiling is promised by this principle.
  M008 remains the operational qualification dependency, and
  `deployment-capacity` M009 remains blocked until it is satisfied.
- Any candidate runtime or ceiling carries a public-posture comparison and
  review obligation. A multi-thread candidate would additionally require
  runtime-lifecycle, cancellation, disconnect, and generation-retirement
  qualification.
- A transport ceiling is reached before application authentication; a larger
  ceiling can increase pre-auth resource exposure and is not itself abuse
  protection.

### Neutral or deferred

- No runtime flavour, ceiling value, status code, or overflow policy is chosen
  here. The evidence and a later accepted implementation decision own those
  choices.

## Compatibility and migration

This conditional principle authorizes no runtime, transport-ceiling, schema, or
configuration change. It adds no configuration leaf: any future posture-scoped
values remain code-owned and resolved from the existing capacity axis. Until a
separately accepted implementation decision follows the evidence gate, all
profiles keep current behavior and qualification claims.

## Security and reliability implications

The EggServe connection and in-flight ceilings are transport-level admission
limits. EggServe is configured with a streamed request-body policy at that
boundary; the transport ceilings apply before a request reaches Axum's
`authenticate` middleware, which passes the body onward to application
handlers. The inference body-admission layer remains the application owner of
that request-body budget. Transport slots can therefore be occupied before
authentication; they are not authentication, authorization, rate limiting, or
proof against unauthenticated resource use. Preserve the existing auth, budget,
model-policy, raw-body-budget, and response semantics.

Inference request bodies are collected under the application raw-body budget;
response bodies are streamed. Qualification
must exercise the full downstream response-body lifetime, including completion
and client cancellation, rather than treating a connected socket or handler
return as a completed stream. Record transport-level saturation separately
from application authentication/admission outcomes: existing application
`401`/`429` meanings are unchanged, and this ADR defines no transport status
code or retry contract.

Any later multi-thread runtime must preserve the routing selection lock's
no-await boundary, single active generation, generation-lease admission
authority, and cancellation, disconnect, and retirement semantics.

## Verification

Before a production change or its separate implementation decision:

- Complete `public-deployment` M008 open-stream qualification under an
  explicitly declared public capacity posture on representative hardware.
- Compare current baseline and candidate runtime/ceiling under the same declared
  public posture and controlled workload/provider/storage conditions; report
  finite requests separately from concurrent open streams.
- Observe the response-body lifetime and actual transport/application outcome
  at and beyond saturation without assuming a status code. Keep
  `deployment-capacity` M009 blocked until this qualification and review.
- Confirm evidence supports the candidate before accepting an implementation
  decision; otherwise retain the current runtime and ceilings.

After implementation (only under a separately accepted decision):

- Test that capacity resolution uses one code-owned projection and preserves
  `local`/`inherit` behavior and qualification claims.
- Exercise the selected runtime and transport path, including stream completion,
  client cancellation, disconnect, and generation retirement.
- Run the serial Rust matrix in both feature profiles and the focused
  server-transport and runtime-lifecycle targets.

## Supersession

None. This record refines ADR-0013 decision 7 by naming the evidence and the
owner for one class of relaxation; it does not supersede ADR-0013, and it
leaves ADR-0038 and `routing-policy-capacity` M003 untouched.
