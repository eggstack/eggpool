# ADR-0013: Deployment profiles and authorized upstream redistribution

Status: accepted

Date: 2026-12-01

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture`
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
- `plans/002-long-term-roadmap.md`

Affected subsystem roadmaps:

- None registered. This decision authorizes a future operator-deployment
  roadmap; it does not create one.

## Context

EggPool's canonical product was defined as a single on-prem, LAN-hosted
instance administered by a local owner, with an optional local-users mode for
small teams. The specification excluded, as non-goals, hosted
organization/tenant service, public self-registration, built-in internet
exposure, remote IAM/SSO, and any billing service. At least eight separate planning
records restate that posture, and several closures passed by explicitly
respecting it.

A product direction now exists to grow an optional, production-ready,
public-facing deployment from the same codebase while keeping the local/on-prem
profile canonical and the default. That direction contradicts the specification
non-goals as written. It cannot be implemented as a series of implementation
plans, because every one of them would read as a non-goal violation and would
fail its own closure check.

Two facts constrain the decision.

First, resale is not a universal right. Serving paid third-party traffic
against an upstream account is only permissible when that upstream's terms
explicitly permit the intended redistribution and the operator has that
approval. Operator self-use — including the bundled `opencode-go` profile —
is unaffected by this constraint and remains valid.

Second, the existing monetary figures are explicitly advisory. Budget
enforcement defaults to `estimated`, hard USD budgets require an
operator-supplied tariff, unknown-token and unknown-cost requests are counted
as first-class facts, and the admin surface states that estimated USD "is not
an invoice". Charging money from those numbers would be a correctness defect,
not a feature.

## Decision drivers

- Keep the local profile canonical, default, and unchanged for existing
  operators.
- Do not fork the runtime or maintain a second product tree.
- Preserve the evidence gate on performance: optional profiles must not
  silently relax the single SQLite gate, the streaming bridge, or the
  `current_thread` runtime.
- Make public exposure an explicit operator opt-in with its own required
  configuration, never a default or an accident of binding a non-loopback
  host.
- Keep the paid path honest: a billable fact is settlement evidence, not a
  derived estimate.

## Considered options

### Option A — Amend the specification; add opt-in deployment profiles to the existing binary

Introduce named deployment profiles selected by configuration. `local` stays
the default and the only profile with a fully qualified envelope.
Operator-public profiles are opt-in, additive, and gated on their own
prerequisites. The specification's blanket prohibition becomes a
default-profile requirement plus explicit operator obligations.

Benefits: one runtime, one schema lineage, one test matrix; the local
experience is preserved by construction; each public capability can be
qualified independently and disabled wholesale. Costs: the specification loses
its simple "not a public product" framing, so every future closure has to check
profile behavior rather than a single global ban.

### Option B — Keep the non-goals; build the public product as a separate repository or product

Benefits: the existing specification and threat model stay untouched; no risk
of weakening on-prem defaults. Costs: two runtimes, two schemas, duplicated
routing/wire/budget work, and a permanent divergence between the thing that is
tested and the thing that is sold. Rejected: it contradicts the stated intent
to grow this codebase into that deployment.

### Option C — Rewrite the specification as a SaaS-first product

Benefits: simplest narrative. Costs: demotes the SBC/on-prem experience that
the project's engineering evidence, qualification corpus, and installer all
serve; would push production-cloud machinery into defaults that must stay
small. Rejected as disproportionate to the request.

## Decision

EggPool is one runtime with named deployment profiles, selected explicitly by
operator configuration. The specification is amended as follows.

1. **Profile set.** `local` is the canonical, default profile and keeps
   today's behavior exactly. Operator-public profiles — an invited-user
   variant and a paid variant — are opt-in and inert unless selected and
   fully configured.
2. **Local remains canonical.** Every specification invariant continues to
   apply to the `local` profile. An optional profile MUST NOT alter `local`
   behavior, defaults, or qualification claims.
3. **Upstream authorization is a prerequisite, not a configuration detail.**
   A public profile MUST serve only upstream accounts whose terms explicitly
   permit the intended redistribution and for which the operator holds
   approval. The operator attests this per account. Accounts without that
   attestation remain usable under `local` and are not eligible for a public
   profile. Bundled provider profiles keep their identity and are not
   re-scoped by this decision.
4. **The project is software; the operator is the service.** EggPool MUST NOT
   operate a hosted service, act as merchant of record, or store payment
   instruments. A billing integration is a metering-and-settlement boundary
   only.
5. **Billable usage is a separate authority.** A paid profile MUST derive
   charges from an immutable settlement record produced by the billing
   boundary. Advisory estimates, retained request telemetry, and dashboard
   totals MUST NOT be the basis of a charge.
6. **Public exposure stays operator-owned at the edge.** TLS termination,
   ingress, and abuse filtering remain operator-owned. The profile decision
   does not add an in-process public ingress.
7. **The performance gate survives the amendment.** Profile selection does not
   by itself justify relaxing the single SQLite gate, the streaming bridge, or
   the `current_thread` runtime. Any such change requires measurements taken
   under the profile that motivates it, and a separate accepted decision.

## Consequences

### Positive

- The direction is now expressible in plans that can pass their own closures.
- The local profile's guarantees become explicit rather than incidental.
- The two highest-risk defects — reselling unauthorized upstreams, and billing
  from estimates — are excluded by decision rather than discovered in review.

### Negative

- The specification's non-goals become conditional, which makes every future
  closure check more expensive to reason about.
- A public profile materially widens the threat model: unauthenticated
  registration, credential stuffing, and per-IP abuse become real concerns on
  a surface that currently assumes a trusted LAN.

### Neutral or deferred

- Concrete limit windows (five-hour session, weekly, monthly), tier objects,
  the public site surface, and any performance work are implementation
  decisions deferred to future milestone plans.
- Whether a public profile is ever shipped is a product decision this ADR does
  not make.

## Compatibility and migration

No configuration, storage, protocol, or API change is authorized here.
Existing installations continue to load unchanged and resolve to `local`.
Migrations remain append-only. A future public profile that needs new durable
facts adds new migrations rather than editing v1–v69.

## Security and reliability implications

- `local` keeps the current posture: loopback or trusted-LAN, browser sign-in
  only over loopback or trusted HTTPS proxy transport, personal tokens for
  inference.
- A public profile introduces a new unauthenticated surface. It MUST fail
  closed when its required ingress trust, abuse controls, or upstream
  authorization evidence is absent — the failure mode is "profile does not
  start", never "profile starts degraded".
- Durable holds, cancellation-driven slot release, and restart reconciliation
  are prerequisites for a paid concurrency guarantee, not optional polish.
- No credential, payment instrument, or provider secret may enter diagnostics,
  logs, or retained telemetry under any profile.

## Verification

A future implementation conforms when:

- `local` behavior and its qualification envelope are unchanged with all
  optional profiles disabled;
- an optional profile refuses to start when its declared prerequisites are
  missing;
- an account without a redistribution attestation cannot be selected by a
  public profile;
- charges reconcile against the settlement record and never against request
  telemetry or advisory estimates;
- the specification, terminology, and roadmap documents agree with the
  implemented profile set.

## Supersession

None. This ADR amends the specification sections named above; it does not
supersede an earlier ADR.
