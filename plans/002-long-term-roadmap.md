# EggPool Long-Term Roadmap

Status: execution roadmap for `plans/000-long-term-specification.md`

Terminology: `plans/001-terminology-and-domain-model.md`

This roadmap orders the work needed to sustain the EggPool end state while
preserving a working proxy at every stage. Each phase MUST leave the
repository coherent and MUST include focused implementation plans, tests,
documentation, and closure evidence before dependents are treated as ready.

Dependency-ordered, not calendar-ordered. Parallel work only where noted.

## Cross-phase execution rules

Every phase MUST:

1. preserve generation-owned execution and fail-closed reload/restart semantics;
2. keep `server/*` thin (no coordinator retries/finalization);
3. keep credentials, prompts, raw bodies, cache keys out of persistence/logs/diagnostics;
4. maintain `--no-default-features` compile/test parity;
5. run the serial Rust suite (`--test-threads=1`) and the repo lint matrix before claiming closure;
6. update `architecture/` docs and static guards with code;
7. record explicit exit evidence in the implementation plan or closure record;
8. keep profile-gated behavior inert unless its deployment profile is selected
   and its declared prerequisites are satisfied (ADR-0013).

## Phase 0 — Planning-governance bootstrap (this transition)

Objective: land the CodeGG-style hierarchy without touching runtime.

- Deliverables: `plans/README.md`, `000–003`, `registry.md`, `adrs/` +
  `subsystems/` + `implementation/` + `closure/` + `archive/` READMEs,
  expanded `plan` skill, first `planning-governance` roadmap + M001 plan +
  closure.
- Exit criteria: legacy flat plans untouched; registry truthful; closure
  record with requirement→evidence matrix; `git diff --check` clean.
- Status: active (Plan 251).

## Phase 1 — Transport and admission hardening (sustaining)

Objective: preserve Plans 243/250 transport posture and Plan 249 admission
coverage across dependency bumps.

- Representative work: Eggress/Eggfetch/EggServe requalification passes,
  inference-route classification guards, body-admission limit enforcement.
- Dependencies: none beyond current baseline.
- Exit criteria: exact-pin + feature-graph + footprint + no-default build
  evidence per requalification.

## Phase 2 — Runtime-lifecycle parity (startup ≡ reload construction)

Objective: unify startup and reload construction behind one builder with
all-or-nothing commit semantics (legacy flat Plans 001–010 direction,
restated under the new convention; NOT reopened automatically — each slice
needs a fresh subsystem roadmap milestone with current baseline evidence).

- Dependencies: Phase 0 (planning only); each milestone needs current
  `runtime_lifecycle/` + `config_reload_policy.rs` evidence.
- Exit criteria per slice: atomic publication, failed-candidate resource
  closure, no stale-lease fallback, legacy mirror consistency.

## Phase 3 — Persistence and publication bounds

Objective: bound restart/reload/backup/restore/recovery for the single-gate
SQLite path before any checkpoint-policy change (Plan 240 handoff constraint).

- Dependencies: Phase 2 slices touching publication/finalization are
  interface dependencies (stable ownership contract required).
- Operational gates: SBC loopback evidence where the claim is about SBC
  behavior; hosted CI alone does not close SBC claims.

## Phase 4 — Operations, integrations, and deployment

Objective: keep `operations/` lifecycle/status/integrations, the
`eggpool-connect` helper, and release/packaging coherent with runtime
changes.

- Rules: reusable policy crates stay neutral; EggPool `Config`/catalog/DB
  IO stays in `operations/integrations.rs`; helper never implies Windows
  proxy support.

## Phase 5 — Optional on-prem small-team access and budgeting

Objective: add identity-bound use of a single locally administered EggPool
instance without regressing the solo owner's SBC/microSD and LAN experience.
Small teams are expected primarily on ordinary on-prem servers with durable
storage; Pi/microSD tests are a lightweight solo regression baseline, not the
default team throughput acceptance target. Authorized clients may route to
operator-configured hosted or self-hosted LLMs; all provider secrets/topology
remain under TOML/environment ownership. A granted member may submit one
bundled-provider secret through the server for an account only that member
can spend. Solo installs keep shared operator accounts and do not ask for a
personal upstream key.

- Authority: `plans/adrs/ADR-0002-on-prem-user-identity-and-policy-boundaries.md`,
  `plans/adrs/ADR-0010-personal-upstream-account-custody.md`,
  and `plans/subsystems/on-prem-user-access-roadmap.md`.
- Order: secure administrator bootstrap and user credentials; browser-session
  and route authorization; principal propagation/attribution; model-policy
  profiles; durable user budgets; web administration/client projection; small-team
  physical hardware and migration qualification.
- Integration edges: preserve generation leases, publication/finalization
  ownership, provider quota eligibility, single SQLite gate/WAL/NORMAL, and
  compatible Chat/Responses/Messages client authentication.
- Non-goals: multi-organization/tenant hosted management, mandatory cloud/SSO,
  unqualified claims about 50 concurrent generations, and any public exposure,
  registration, or paid access under the `local` profile. Public profiles
  (ADR-0013) belong to Phase 6, not this phase.
- Completion: legacy upgrade preserves data and access; fresh bootstrap is
  fail closed without defaults; downstream credentials, agent configuration,
  status CLI and browser access work after identity cutover; user policy
  cannot be bypassed via virtual routing or alternate surfaces; per-user
  budgets recover across cancellation/restart. Measured solo SBC/microSD
  evidence demonstrates light footprint; representative ordinary on-prem
  server evidence scopes team concurrency claims honestly.

## Phase 6 — Optional operator public deployment (opt-in profiles)

Objective: let an operator select a public-facing deployment profile — invited
users first, paid access later — from the same runtime, without changing the
`local` default, its threat model, or its measured envelope.

- Authority: `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`;
  specification §1, invariants 13–14, §5, and §6.
- Dependencies: Phase 5 (identity, profiles, budgets) for the invited-user
  slice; Phase 3 (publication bounds) for any paid concurrency guarantee. Hard
  on an accepted decision before any public surface is exposed.
- Representative work: a profile selector that is inert unless chosen; a
  fail-closed startup check for profile prerequisites; the factual enabled-
  account prerequisite (ADR-0041 retires the per-account attestation);
  additional limit windows (session-anchored
  five-hour, weekly, monthly) and per-plan limits; an operator-customizable
  public site surface kept separate from the admin dashboard; a billing
  metering/settlement boundary owning its own immutable record.
- Exit criteria per slice: `local` behavior and its qualification envelope
  provably unchanged with every public profile disabled; a public profile
  refuses to start when a prerequisite is missing; no charge derives from
  estimates or retained telemetry; and any performance claim is measured under
  the profile it describes.
- Non-goals: multi-organization tenancy or IAM/SSO, an in-process TLS
  terminator, EggPool as merchant of record, storage of payment instruments,
  and any default that exposes a public surface without explicit operator
  selection.

Phases 2–6 create NO automatic milestones. Subsystem roadmaps are written on
demand when a slice is ready to be reasoned about, with typed dependencies
(hard / interface / soft / operational) and explicit non-goals.
