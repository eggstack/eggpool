# Public Deployment Milestone 12 — Member Rate Tiers

Status: implemented

Repository baseline: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-12--member-rate-tiers`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariant 12: downstream denial is never expressed as provider unhealthiness)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
- None required as scoped. This milestone adds optional per-member ceilings to an existing authorization profile. It does not change authentication semantics, generation or lease ownership, a public protocol, or the reload boundary.
- Stop condition: if review classifies a profile-carried rate ceiling as a competing authority with `[admission_fairness]`, write the ADR before implementing.

Primary class: capability

## 1. Objective

An operator can give each member class its own request-rate posture — concurrent requests, requests per minute, and requested tokens per second — so a prepaid consumer can carry a generous tier while a low-priced plan carries a tight one. The tier is a property of the member's authorization profile, so a plan that references a profile gets it with no second assignment, and a member with no plan falls back to the default member profile. This milestone applies one ceiling set per member. Which ceiling set applies when a member also holds a prepaid balance is Milestone 14's decision under ADR-0016, and it reuses the projection this milestone builds.

## 2. Why this milestone is ready

- M003 of this subsystem is closed: plans already materialize `source = 'plan'` budget rules, including a model-scoped `max_concurrent`.
- `ModelPolicyService::snapshot(user_id)` already resolves an immutable per-user profile snapshot per request, with a revision-keyed cache, and `coordinator/endpoints.rs` already uses it for model authorization. Adding fields rides an existing read.
- `rust/assets/db/migrations/0063_default_member_profile.sql` already links `policy_state.default_member_profile_id` to `policy_profiles(id)`, so the no-plan fallback exists.
- No hard dependency. M011 is a soft dependency only: a free model is subject to the same tier, and this milestone does not require M011 to land first.

## 3. Current implementation evidence

- `rust/src/user_budget.rs`: `BudgetWindow` is `Day`, `FiveHour`, `Week`, `Month`; a rule may cap requests, tokens, microdollars, and `max_concurrent`, optionally for one model; matching is by user and either all models or one model; the concurrent check counts active durable reservations across windows. There is no per-second dimension.
- `rust/src/commercial_plan.rs`: assignment materializes plan limits as `user_budget_rules` rows with `source = plan` and deletes only plan-sourced rows; an operator's ad-hoc rules are never touched. A plan limit may be model-scoped.
- `rust/src/request/admission_fairness.rs`: a process-local 60-second token bucket with optional per-principal and global requests-per-minute, ephemeral across restart, consulted by `server/middleware.rs` before body collection. It has no token or concurrency dimension and no per-user configuration.
- `rust/src/config.rs`: the fairness defaults are unset, so the limiter is inert unless an operator configures it.
- `rust/src/instance_budget.rs`: the instance ceiling carries the same request, token, cost, and concurrency dimensions and is checked beside the user budget in `coordinator/publication.rs`.
- `rust/src/model_policy.rs` and `rust/assets/db/migrations/0058_model_policy.sql`: `policy_profiles` carries `default_effect`, `preferred_model_id`, an unread `quota_policy_id`, and `version`; `profile_model_rules` carries per-model allow/deny; revision triggers already bump `policy_state.revision` on every profile insert, update, and delete.
- The user-level `max_concurrent` ceiling is durable and enforced through active reservations; no per-second token ceiling exists anywhere in the budget, plan, or config owners.

## 4. Invariants that must not regress

- Routing stays deterministic and load based; a member limit never enters candidate scoring and never makes an account look unhealthy.
- A downstream rate refusal is an admission decision: it releases the routing claim, consumes no provider attempt, writes no request row, and creates no account backoff.
- One profile snapshot per request; a profile or plan edit during an in-flight request cannot change that request's ceiling.
- Existing ceilings intersect rather than replace: a user rule, an instance rule, and a profile tier all apply, and the smallest applicable limit wins.
- Existing behavior is unchanged when no profile carries a rate field.
- `admission_fairness` remains the process-wide and per-principal baseline; a profile tier narrows it and never widens it.
- Migrations stay append-only; the four-window vocabulary guard and the plan-materialization guard keep passing.

## 5. Scope

### In scope

- Three nullable ceilings on `policy_profiles`: maximum concurrent requests, maximum requests per minute, maximum requested tokens per second.
- Profile snapshot projection of those ceilings.
- Admission enforcement of all three, with the intersection rule.
- Plan and profile admin surface, audit rows, and CLI projection.
- A default-tier story: a member with no profile assignment resolves the default member profile, whose ceilings are the default tier.
- An explicit statement of what account type means here: it is the authorization profile. A prepaid member holds no plan, so their type is whichever profile is assigned. Milestone 14 adds a designated prepaid profile and selects between it and a plan's profile by the funding source, under ADR-0016; this milestone applies the member's own profile.
- Documentation and tests.

### Explicitly out of scope

- Per-model downstream rate tiers. The tier is per member class; per-model differentiation is a follow-up if evidence asks for it.
- Durable rate counters. The per-minute and per-second buckets are process-local and reset on restart, matching the existing fairness limiter; only concurrency uses durable reservations.
- Upstream per-provider and per-model capacity (routing-policy-capacity M003).
- Any deployment-profile change, any payment change, and any plan pricing change.
- Replacing `admission_fairness` or removing its configuration keys.

## 6. Required production changes

### Storage

- Append-only migration (v77, or the next free version if another milestone lands first) adding three nullable `CHECK`-positive columns to `policy_profiles`: `max_concurrent`, `max_requests_per_minute`, `max_tokens_per_second`. Null means inherit. The existing revision triggers already cover updates; no new trigger is required.
- `rust/assets/db/migrations/checksums.json` and `rust/assets/runtime-manifest.json` are re-locked together.

### Profile model

- `rust/src/model_policy.rs`: carry the three ceilings in the profile row, the profile summary, validation, create, and update paths. Validation rejects zero, negatives, and values above a fixed bound; it never clamps.
- `ModelPolicySnapshot` gains the resolved ceilings for the user's effective profile, including the default-profile fallback.

### Admission

- `rust/src/coordinator/endpoints.rs` already resolves the authorization snapshot per request. Pass the effective ceilings into publication as admission facts; do not read the profile a second time.
- Concurrency: inside the existing publication transaction, extend the reservation concurrency check so the effective ceiling is the minimum of the profile ceiling, the matching rule ceiling, and the instance ceiling. The check remains a count over active reservations in the same transaction.
- Requests per minute: extend the existing process-local fairness bucket so the per-principal rate is the minimum of the configured global per-principal rate and the profile ceiling. No new task and no new lock.
- Tokens per second: one more process-local token bucket keyed by principal, refilled per second, charged with the conservative worst-case token proof the budget hold already uses. When a profile declares a token rate and no conservative proof exists, the request is refused with the existing non-enforceable outcome rather than admitted unpriced.
- No second database connection, no per-request write, and no network call is added.

### Surfaces

- The profile admin page and its POST routes accept and render the three ceilings, with an empty field meaning inherit.
- One audit row per profile mutation already exists; the plan must prove the rate fields are covered by it rather than adding a second audit path.
- `eggpool` profile listing shows the resolved ceilings and their source.

## 7. Ordered work packages

### Work package A — Durable tier fields

Intent: an operator can set a member class ceiling without inventing a second policy object.

Acceptance evidence: create, update, clear, and reject a profile with each ceiling; the revision bump is observable and a fresh database plus a v76 upgrade both migrate cleanly.

### Work package B — Snapshot projection and fallback

Intent: the effective ceilings reach admission in the existing snapshot.

Acceptance evidence: a user with an assigned profile, a user on the default profile, and a user with no profile all resolve deterministic ceilings, and the cached snapshot invalidates on a profile edit.

### Work package C — Concurrency intersection

Intent: a low-priced tier actually limits concurrency without bypassing the existing rule ceiling.

Acceptance evidence: with a profile ceiling of 2, three concurrent requests admit two and refuse the third; with a looser profile ceiling and a tighter rule ceiling, the rule wins.

### Work package D — Requests-per-minute and requested-tokens-per-second

Intent: the two instantaneous rates are enforced cheaply and honestly.

Acceptance evidence: a burst above the minute rate is refused with the existing fairness outcome; a request whose worst-case token proof exceeds the token bucket is refused; both refill and both reset on restart as documented.

### Work package E — Surfaces, docs, and guards

Intent: the operator can see and revert a tier, and the docs describe the intersection and the restart reset.

Acceptance evidence: admin render, CLI projection, documentation, and the existing guards all pass.

## 8. Failure, cancellation, restart, contention semantics

- A concurrency refusal occurs inside the publication transaction and rolls it back exactly as the balance refusal does: no request row, no attempt, claim released.
- The minute and second buckets take no durable state. A process restart resets them; the documentation must say so, and a burst immediately after restart is bounded by the refilled capacity, not by history.
- A cancelled or failed request never retains a concurrency slot: the reservation is released by the existing terminal path.
- Concurrent admissions against the same principal are serialized by the existing admission transaction for concurrency, and by the bucket's own lock for the two rates.
- A profile edit during flight cannot change an admitted request's ceilings, because the snapshot is captured at admission.

## 9. Compatibility and migration

- Additive columns only; no table rebuild and no CHECK vocabulary change. Existing profiles read as inherit and behave exactly as today.
- No configuration key is added or removed. `[admission_fairness]` keeps its meaning as the instance baseline.
- Plan materialization is unchanged: a plan still materializes budget rules; the tier rides the profile the plan already references.
- Existing ad-hoc `max_concurrent` rules keep working; the effective value is the intersection.

## 10. Required tests

- Migration: empty database and v76 upgrade; checksum and manifest guards.
- Unit: profile validation bounds; snapshot fallback; effective-ceiling intersection.
- Integration: concurrent admissions against a profile ceiling; minute-burst refusal; token-budget refusal and refill; no request row or attempt on refusal.
- Regression: with no profile ceiling set, behavior is identical to the baseline, including the existing fairness tests.
- Guard: `tests/tooling/test_budget_window_vocabulary.py` and the plan-materialization guard still pass; no new window value is added.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_plans -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib model_policy:: -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- `docs/deployment.md`: tiers, the intersection rule, the default member profile as the fallback tier, and the process-local reset.
- `docs/api-reference.md`: the additional refusal outcomes and their stable codes.
- `architecture/deep-dive-routing.md` and the model-policy section of `architecture/overview.md`: where the ceilings are enforced and why they never touch scoring or health.
- `AGENTS.md` migration range and `CHANGELOG.md`.

## 13. Acceptance criteria

- Two members on different profiles observe different concurrency, minute-rate, and token-rate ceilings under the same load.
- A member with no plan and no profile assignment gets the default tier, and an operator can change that tier without touching individual users.
- A refusal creates no request row, consumes no provider attempt, and does not affect account health or backoff.
- With every ceiling unset, the instance behaves exactly as the baseline.

## 14. Stop conditions

- Stop if the tier requires a second admission transaction, a second connection, or a per-request durable write for the minute or second rate.
- Stop if the change would widen an existing ceiling instead of intersecting with it.
- Stop if the profile snapshot cannot carry the fields without a second read on the hot path; that is a different design.
- Stop if the work starts changing plan pricing or the payment boundary.
- Stop if the work would derive the tier from commercial state here. That is Milestone 14 under ADR-0016, which owns the preference, the expiry, and the two-source resolver; this plan stays at one ceiling set per member.

## 15. Closure evidence required

- Focused and full serial results, labeled local or CI.
- The four concurrency outcomes, the minute-burst outcome, and the token-refusal outcome with row counts and claim state.
- The default-tier fallback shown with two members and one profile edit.
- A statement that the buckets are process-local and reset on restart, and that no per-model tier exists.

## 16. Handoff notes

- Rust tests are serial; run the budget, plan, admin, and migration targets before the workspace suite.
- `rust/src/coordinator/endpoints.rs` is the single admission boundary. Do not add a second profile read in middleware.
- Do not add a per-second window to `BudgetWindow`. The durable vocabulary stays four values and is guarded.
- Keep the profile projection a value type, not a per-request query: Milestone 14 adds a second ceiling set to it and must not need a second read on the hot path.
- Keep refusal codes bounded and secret-free; no user name, plan name, or model id in a rate diagnostic.
