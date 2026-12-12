# Deployment Capacity Milestone 4 — Public Code-Owned Admission Defaults

Status: implemented

Repository baseline: the deployment-capacity M001 closure commit on branch
`feat/routing-exposure-provider-family-correction`, schema head v86. This
milestone claims no migration: it adds no storage.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-4--public-code-owned-admission-defaults`
- `plans/subsystems/deployment-capacity-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (accepted): the profile authority and the precedent for a code-owned
  default that applies only on an operator-public surface. Decision 7 is
  preserved — this milestone changes no concurrency authority, no gate, no
  bridge, no runtime, and no selection lock.
- None required for the defaults themselves. An admission rate ceiling is an
  operator-configured short-window control that already exists and is already
  live-reloadable.

Primary class: capability

## 1. Objective

Give a declared public capacity posture a code-owned short-window admission
default where the operator configured none, so one caller cannot consume the
instance without the operator having to discover four configuration keys.

At the end of this milestone an operator can write
`[deployment].capacity = "public"`, declare one admission rate, and know
that the other one is supplied by the instance at a stated value. The console
and a secret-free startup notice state both values, so the effective
ceiling is never a number only the code knows.

An explicit operator value always wins. `local` and `inherit` are unchanged.

## 2. Why this milestone is ready

Hard dependency closed: deployment-capacity M001 shipped the capacity
posture, its resolution, and its fail-closed prerequisite set, and the
posture is available to the request path through
`rust/src/runtime_lifecycle/generation.rs`.

The interface dependency on `routing-policy-capacity` M003 is discharged
without borrowing its vocabulary, and the reason is recorded here rather than
assumed. That milestone's overflow vocabulary is *upstream concurrency
overflow* — a routing exclusion with a reason code — and its own deferred
work explicitly excludes "admission-level global queueing" and "upstream
request-rate and token-rate caps". An admission refusal is therefore not
that milestone's overflow: it is the existing `AdmissionFairnessLimiter`
refusal, which already owns its own vocabulary (`429`, the
`x-eggpool-admission-scope` header, and the `Retry-After` value). This
milestone therefore applies its defaults to the existing limiter and creates
no second refusal vocabulary, no second rate limiter, and no second
reason code. The recorded deviation from the roadmap's interface edge is:
the public default reuses the existing admission-fairness refusal instead
of the routing-overflow vocabulary, because the routing-overflow vocabulary
describes a different event.

## 3. Current implementation evidence

- `rust/src/request/admission_fairness.rs` owns the short-window admission
  control: `AdmissionFairnessPolicy { requests_per_minute_per_principal,
  global_requests_per_minute, max_tracked_principals }`, a 60-second token
  bucket per principal plus one global bucket, and
  `AdmissionFairnessDecision::{Disabled, Allowed, Limited}`. A `Limited`
  decision becomes a `429` with the `x-eggpool-admission-scope` header and a
  `Retry-After` value.
- `rust/src/config.rs::AdmissionFairnessConfig` carries the three operator
  leaves. `requests_per_minute_per_principal` and
  `global_requests_per_minute` are `Option<u32>`, so an absent rate leaves
  that rule disabled, and both are live-reloadable
  (`rust/src/config_reload_policy.rs`).
- `rust/src/server/middleware.rs::admit_inference_body` builds the fairness
  policy per request from the active generation's configuration and the
  member's own rate tier, through `effective_principal_rate`. That helper
  already answers "the operator's value, else the member's tier", so the
  code-owned default enters as the last fallback and never displaces
  either.
- `rust/src/model_policy.rs::OPERATOR_PUBLIC_MEMBER_DEFAULT_RATE_TIER` and
  `resolve_operator_public_member_rate_tier` are the code-owned-default
  precedent: a constant in the module that owns the concept, applied only
  under a stated condition, leaving an explicit or partial configuration
  untouched.
- The same precedent's two surfaces exist: `rust/src/server/mod.rs` emits a
  secret-free startup notice naming the three default values, and
  `rust/src/server/dashboard/render/admin.rs` states the same defaults in the
  console.
- `rust/src/deployment.rs::ResolvedCapacity` carries the posture and the
  declaration as two separate facts, so a consumer can ask "is this a
  declared public posture" without re-deriving it.

## 4. Invariants that must not regress

- An explicit operator value always wins. A configured rate is never
  overridden, rounded, or replaced.
- `local` and `inherit` are byte-identical to the baseline. No rate, ceiling,
  refusal, or response status moves for an instance that did not declare a
  public posture.
- One refusal vocabulary. The default changes which rate applies, never what
  a refusal looks like: the same `429`, the same scope header, the same
  `Retry-After`.
- No second limiter. The existing token bucket is the only short-window
  admission control, and the code-owned default only chooses its capacity.
- The member's own entitlement still wins over the code-owned default. A
  member tier below the default is not raised by it.
- No posture is a permission. The default bounds admission; it never widens
  authentication, authorization, model policy, budget enforcement, or
  exposure.
- The concurrency authorities are untouched: the single SQLite gate, the
  streaming bridge, the `current_thread` runtime, and the routing selection
  lock are unchanged, and ADR-0013 decision 7 is preserved.
- Diagnostics are secret-free and bounded: two integers and a scope name.

## 5. Scope

### In scope

- Two code-owned public defaults: a per-principal rate and a global rate.
- Their application, as the last fallback, to the existing fairness policy.
- The posture's projection onto the generation, so the request path reads a
  resolved value rather than re-resolving it.
- The console statement and the secret-free startup notice.
- Template and operator documentation.

### Explicitly out of scope

- Concurrency caps, bounded queues, and time-based overflow. Those belong to
  `routing-policy-capacity` M003 and to the provider pool, and this
  milestone changes neither.
- Provider pool sizes, timeouts, and the admission wait. M001 checks them;
  the operator sets them.
- A second rate limiter or a second refusal vocabulary.
- The member rate tier, the token ceiling, and the concurrency ceiling.
- Any measurement claim. That stays with the posture-labelled qualification
  milestone.

## 6. Required production changes

**The defaults.** `rust/src/deployment.rs` gains two constants beside the
posture vocabulary:

- `PUBLIC_REQUESTS_PER_MINUTE_PER_PRINCIPAL: u32 = 120` — the fairness
  ceiling for one caller: 120 requests per minute, a burst of 120.
- `PUBLIC_GLOBAL_REQUESTS_PER_MINUTE: u32 = 180_000` — the instance-wide
  backstop: 180,000 requests per minute, which is 3,000 requests per
  second. This is the order of magnitude a public deployment is sized for,
  so the default bounds a runaway without throttling the intended load. An
  operator that wants a different envelope configures it explicitly.

The per-principal default is deliberately lower than the global default:
the global rate is the instance's capacity, and the per-principal rate is
the share one caller may take of it.

**The condition.** `ResolvedCapacity` gains a predicate that answers
"declared public posture": the posture is `Public` *and* the declaration is
`Declared`. An inherited posture never qualifies, so an existing
operator-public instance keeps its current behaviour until the operator
writes the leaf.

**The projection.** `rust/src/runtime_lifecycle/generation.rs` carries the
resolved capacity beside the resolved deployment profile, resolved once from
the candidate configuration, with an accessor. The request path reads the
projected value; it never re-resolves the posture per request.

**The application.** `rust/src/server/middleware.rs::admit_inference_body`
resolves the effective rates as:

1. the operator's configured rate, when there is one;
2. otherwise the member's own rate tier, for the per-principal rate only;
3. otherwise the code-owned public default, when the posture is a declared
   public posture.

The existing `effective_principal_rate` helper gains the third fallback as a
parameter rather than a second helper, so the precedence is stated once. The
global rate keeps its own two-step resolution. A declared public posture
therefore fills exactly the half the operator left unset — which is what
the M001 prerequisite set implies, because it requires at least one
declared admission rate and not two.

**The surfaces.** `rust/src/server/mod.rs` emits one secret-free startup
notice naming the two effective defaults, beside the existing
operator-public member rate notice and in the same shape.
`rust/src/server/dashboard/render/admin.rs` states the same two values in
the console, beside the existing member-default statement.

## 7. Ordered work packages

### Work package A — The constants and the condition

Intent: one owner for the vocabulary, one predicate for the condition.

Required changes: the two constants in `rust/src/deployment.rs` and the
declared-public predicate on `ResolvedCapacity`.

Acceptance evidence: a unit test asserts the constants' exact values and
that the predicate is true only for a declared public posture — false for
an inherited public posture, a declared local posture, and an inherited
local posture.

### Work package B — The projection and the application

Intent: the request path reads a resolved posture and applies the default
as the last fallback.

Required changes: the generation's projection and accessor; the fairness
policy construction in the middleware.

Acceptance evidence: a unit test over the rate resolution proves the
precedence in all four combinations — an operator value with a public
posture, an operator value without one, a member tier with a public
posture, and neither with a public posture. A router-level test proves that
a declared public posture with no configured global rate refuses with the
global scope after the code-owned global capacity is exhausted, and that
the same instance without the posture does not.

### Work package C — The operator surfaces

Intent: the effective ceiling is never a number only the code knows.

Required changes: the startup notice and the console statement.

Acceptance evidence: a test asserts the notice and the console statement
name both effective values, and that neither names an account, a
credential, or an upstream URL.

### Work package D — Template and documentation

Intent: the operator learns the intent and the arithmetic.

Required changes: `rust/config.example.toml` and `docs/deployment.md`.

Acceptance evidence: the example parses; the release-doc validator passes;
the documentation states the two defaults, the precedence, and the
arithmetic that turns a target request rate into a per-minute bucket
capacity.

## 8. Failure, cancellation, restart, contention semantics

The defaults are constants read per request; there is no new state and no
new failure mode. A refusal is the limiter's existing refusal, with the
existing scope header and `Retry-After`. The token bucket is process-local
and ephemeral across restarts, exactly as it is today. A reload that changes
an operator-configured rate stays live, exactly as it is today. The
posture itself is restart-required, so a running instance never observes two
postures and therefore never observes two sets of defaults.

## 9. Compatibility and migration

No migration, no stored state, and no configuration leaf. An instance that
did not declare a public posture keeps its current rates, including no rate
at all where the operator configured none.

The one observable change is on an instance that declares a public posture
and leaves one of the two admission rates unset: that rate now has a value
it did not have. That is the milestone's purpose, and the operator is told
the value on the console and at startup.

## 10. Required tests

- `rust/src/deployment.rs` unit tests: the constants' values and the
  declared-public predicate across all four posture/declaration
  combinations.
- `rust/src/server/middleware.rs` unit tests: the rate resolution precedence
  in all four combinations, with and without a declared public posture.
- A router-level target: a declared public posture refuses with the global
  scope once the code-owned global capacity is exhausted, and the same
  configuration without the posture does not refuse.
- `rust/tests/capacity_posture.rs`: the posture's interaction with the
  defaults, so the two milestones' surfaces are proved together.
- The tooling guards: the vocabulary owner set and the template's documented
  values.

Serial execution (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `docs/deployment.md`: the capacity posture section states the two
  code-owned defaults, the precedence, and the arithmetic that sizes a
  bucket for a target request rate.
- `rust/config.example.toml`: the admission-fairness block names the
  defaults a declared public posture supplies.
- `architecture/deep-dive-request-lifecycle.md`: the admission section
  names the default and its precedence.
- `AGENTS.md`: only if the module map gains a file. It should not.

## 13. Acceptance criteria

- A declared public posture supplies a per-principal default and a global
  default where the operator configured none.
- An explicit operator value is never overridden.
- `local` and `inherit` are unchanged.
- The refusal is the existing refusal: the same status, the same scope
  header, the same `Retry-After`.
- The console and the startup notice state both effective values, and name
  no account, credential, or upstream URL.
- The member's own entitlement still wins over the code-owned default.

## 14. Stop conditions

Stop and report rather than improvise when: the default would need a second
rate limiter or a second refusal vocabulary; applying the default would
override an explicit operator value; the posture would need to become
live-reloadable; the default would have to be a per-model or per-provider
value, which is the routing owner's vocabulary and not this milestone's;
or the work expands into the provider pool, the upstream admission wait, or
any of the four concurrency authorities ADR-0013 decision 7 protects.

## 15. Closure evidence required

The closure record must contain: the implementation commits; the
requirement-to-evidence matrix; the constants and the precedence, with the
test that proves each combination; the captured startup notice and console
statement; the proof that `local` and `inherit` are unchanged; the refusal
evidence; the commands run with results; and the stated arithmetic the
documentation publishes.

## 16. Handoff notes

- Rust tests are serial; do not parallelise the suite.
- The two defaults are constants in `rust/src/deployment.rs`; do not add a
  second copy of either value in another module.
- The precedence is stated once, in the rate resolution. Do not re-derive it
  at a second call site.
- The posture is restart-required. Do not make the defaults live-reloadable
  on their own.
- The `artifacts/eggpool-eggfetch-030` submodule is expected to show as
  modified in `git status`; never stage it.