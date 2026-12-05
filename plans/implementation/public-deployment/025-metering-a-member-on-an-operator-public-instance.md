# Public Deployment Milestone 025 — Metering a member on an operator-public instance

Status: implemented

Repository baseline: `4d7c41dc` (branch `feat/routing-exposure-provider-family-correction`)

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-25--metering-a-member-on-an-operator-public-instance`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
- `plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md`

No new ADR is required. The milestone adds a default ceiling where an existing
tier is empty; it adds no ceiling source, no window, no reload or restart row,
and no authentication or authorization semantic. ADR-0016's ceiling sets and
their funding-source selection are unchanged.

Primary class: invariant

## 1. Objective

On an operator-public profile, a non-administrator member is never unmetered:
when the resolved rate tier carries no ceiling, a code-owned conservative tier
applies, the operator can see that it applies and which values it holds, and
`local` instances and administrators are untouched.

## 2. Why this milestone is ready

M001 (profile prerequisites), M005 (public site), M006 (registration), and
M015 are closed; M012 (member rate tiers) and M014 (funding-source tiers) are
implemented with their closures pending. The resolver, the tier storage, the
three limiter consumers, and the console surface all exist. No decision is
open: the milestone chooses one default set and one application rule, both
recorded below.

## 3. Current implementation evidence

- `rust/src/deployment.rs::check_prerequisites` requires an attested account,
  registration, `[registration].base_url`, and email only while verification is
  on. It requires nothing about member metering, and it is configuration-only,
  so it cannot see a durable profile or budget row.
- `rust/src/registration.rs::create_member_row` creates an active member and
  assigns `policy_state.default_member_profile_id` only when it is set.
- `rust/assets/db/migrations/0063_default_member_profile.sql` adds that column
  as nullable and seeds nothing.
- `rust/src/model_policy.rs` — `ProfileRateTier` is three optional ceilings and
  `None` means "inherit"; `ModelPolicySnapshot` falls back to the designated
  default member profile's tier, which is empty when no profile exists.
- `rust/src/server/middleware.rs` reads `max_requests_per_minute`;
  `rust/src/request/token_rate.rs` charges the token capacity;
  `rust/src/user_budget.rs::profile_concurrency_exceeded` enforces the
  concurrent ceiling. An empty tier leaves all three unlimited.
- `rust/src/server/dashboard/render/admin.rs` states that budget rules are
  configured per user and instance and that no budget template is copied.
- Live evidence on the review instance: zero `policy_profiles`,
  `default_member_profile_id` is `NULL`, zero `user_budget_rules`, zero
  `instance_budget_rules`; `/site/register` states that an account is created
  immediately; `POST /account/tokens` is session-and-CSRF only
  (`rust/src/server/dashboard/admin.rs::create_personal_token`), the browser
  path passes a session fence (`rust/src/identity.rs::issue_personal_api_token_from_browser`),
  and `SessionFence::validates_actor` permits self-issuance because
  `require_admin` is false when the actor and the target are the same user.
  A self-registered member can therefore reach inference with no operator step.

## 4. Invariants that must not regress

- An explicitly configured ceiling is never narrowed by this milestone: the
  default applies only when the whole resolved tier is empty.
- `local` behavior is unchanged; no member on a local instance gains a ceiling.
- Administrator principals are unchanged.
- Plan-sourced and ad-hoc budget rules keep their existing evaluation, their
  four windows, and their `Hard`/`Estimated` semantics.
- No migration, no configuration leaf, no new window, and no new durable state.
- The 429 path keeps its `Retry-After` header and its fixed detail code.
- Diagnostics stay secret-free: no member name, token, or key in a warning.

## 5. Scope

In scope: one effective-tier resolution rule for operator-public profiles, the
three limiter consumers fed from that one resolution, the operator-visible
statement of the default, and the documentation.

Out of scope: an invented spend cap. A hard token or cost ceiling needs an
operator tariff and a client-declared output bound, and admission already
refuses an unprovable hard limit with `hard_budget_not_enforceable`; defaulting
one would refuse ordinary clients. Also out of scope: automatic plan or budget
provisioning at registration, a new configuration leaf, a refusal to start when
no budget row exists, and any change to the invite or billing flows.

## 6. Required production changes

1. **One resolution point.** Resolve the effective tier once per request at the
   admission boundary that already reads the deployment profile, and feed the
   request-rate check, the token-rate check, and the concurrency check from that
   one value. Do not patch the three consumers independently.
2. **The default set.** When the deployment profile is operator-public, the
   principal is not an administrator, and the resolved tier is empty, apply:
   `max_concurrent = 2`, `max_requests_per_minute = 30`,
   `max_tokens_per_second = 20_000`. These values are part of this plan; a
   different value requires a recorded reason in the closure, not a silent
   adjustment.
3. **An explicit tier wins entirely.** If any dimension is configured, use the
   tier exactly as configured. Document that consequence: configuring only the
   concurrent ceiling also removes the default request and token ceilings.
4. **Operator visibility.** The profile surface states the effective default and
   its values for a public instance, and a readiness line on the same surface
   says whether a designated default member profile and an instance budget rule
   exist. Neither is a refusal. A startup line says once, secret-free, that the
   public default ceiling applies.
5. **Documentation.** `docs/deployment.md` describes the default and how to
   replace it with a designated profile; the changelog records the behavior
   change for an existing public instance.
6. **Rejected alternative, recorded.** Refusing to start an operator-public
   profile without a durable profile and budget row was rejected: the existing
   prerequisite gate is configuration-only, so the check would have to move
   into generation publication, changing where a fail-closed decision lives, and
   it would brick an upgraded instance on restart. The readiness warning plus
   the code-owned default closes the exposure without moving that boundary.

## 7. Ordered work packages

### Work package A — The resolver

Intent: one function answers the effective tier for a principal.

Required changes: a pure resolver over (deployment profile, role, resolved
tier) returning the tier to enforce, with the rule in section 6; wire the
admission boundary to use it for all three consumers.

Acceptance evidence: table-driven unit tests covering operator-public member
with an empty tier, with a partial tier, with a full tier, a public
administrator, and a `local` member.

### Work package B — The limiter proof

Intent: the default is enforced by the real path, not only by the resolver.

Required changes: none beyond A if the boundary is already single; add only
what the wiring requires.

Acceptance evidence: an integration test on an operator-public app state with a
member that has no profile and no rules receives 429 with `Retry-After` after the
configured request budget, and the same fixture under `local` does not.

### Work package C — Operator surface and startup line

Intent: an operator can see the ceiling without reading code.

Required changes: the profile surface text and the startup line, both
secret-free; the readiness line for a missing default profile and instance rule.

Acceptance evidence: rendered console markup in a test and the exact startup
line in the closure.

### Work package D — Documentation

Intent: the behavior is stated where an operator looks.

Required changes: `docs/deployment.md`, `CHANGELOG.md`, and any statement in
`architecture/deep-dive-on-prem-user-access.md` that now reads "empty means
unlimited" for a public instance.

Acceptance evidence: the changed sections quoted in the closure.

## 8. Failure, cancellation, restart, contention semantics

The resolver holds no state: a restart re-derives the same answer and no
migration reconciles anything. A streaming request holds its concurrency slot
and its token charge for its lifetime, as today. A member whose profile or plan
is deleted mid-flight keeps the tier resolved at admission for that request and
gets the default on the next one. The default never mutates a stored tier, so
two concurrent requests cannot disagree about what is configured, only about
which tier is effective, and both compute it the same way.

## 9. Compatibility and migration

No schema, migration, or configuration change. An existing operator-public
instance gains the default on upgrade; that is the intended behavior change and
must be in the changelog and the deployment guide. A `local` instance, a public
administrator, a member with an assigned profile, and any plan-funded member
are byte-identical to today.

## 10. Required tests

- Unit: the resolver matrix from work package A, including the "partial tier is
  used exactly" case.
- Integration: the 429 + `Retry-After` proof on a public profile, and the
  `local` control.
- Negative: an administrator on a public profile is not throttled by the
  default.
- Console: the effective-default text renders only for an operator-public
  profile.
- Serial Rust execution per the repository rule.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `docs/deployment.md` — the default, its values, and how to replace it.
- `CHANGELOG.md` — the behavior change for an existing public instance.
- `architecture/deep-dive-on-prem-user-access.md` — the tier fallback rule.
- Only if the review index gains a row: `architecture/overview.md`.

## 13. Acceptance criteria

- A fresh operator-public instance with zero profiles and zero budget rules
  cannot serve a member request with no request, token, or concurrency ceiling.
- The default values are exactly the three above and are stated in the console
  and at startup.
- An explicitly configured tier is enforced exactly as configured.
- `local` and administrator behavior is unchanged.
- No migration, configuration leaf, or new durable state exists.

## 14. Stop conditions

Stop and report if the work needs a schema change, a new configuration leaf, a
change to `resolve_rate_tier`'s pure signature or ADR-0016's selection rule, a
move of the profile-prerequisite gate, or a hard spend cap to satisfy the
objective. Stop if the default cannot be applied without narrowing an explicit
operator ceiling.

## 15. Closure evidence required

The resolver test names and results, the 429 evidence with `Retry-After` and the
`local` control, the rendered console text, the startup line, and a statement
that no stored tier was modified. The closure must also state that the spend
dimension remains operator-configured and name the console surfaces that show
its absence.

## 16. Handoff notes

The review instance's database is a development artefact and must not be
committed. The three limiters must be fed from one resolution; a fix that
touches only the request-rate check leaves the concurrency and token ceilings
open and is not acceptable. Keep the default values in one code-owned
definition so the console text and the limiter cannot disagree.
