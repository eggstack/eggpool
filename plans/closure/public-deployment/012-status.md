# Public Deployment Milestone 012 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/012-member-rate-tiers.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-12--member-rate-tiers`

Repository baseline reviewed: `4d7c41dc184c4b28f7fc8a9679cab3683258dd72` on branch `feat/routing-exposure-provider-family-correction`, plus the concurrent working-tree changes that became the M011-M014 and M024-M027 change set. The plan's implementation baseline is `941b5403504701fa3b8b6fefe12fbd184d3d92cb`.

Implementation commits or pull requests:

- `abbc3966dd226a7e8cd0fa4e7fe44ae1825db0c4` — the aggregate public-deployment M012 through M017 implementation, which carries M012's migration, profile projection, operator controls, and admission dimensions.
- `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378` — the fail-closed member-policy snapshot correction that closed M012's former high-severity defect.

## 1. Executive finding

M012 is closed. The migration, profile projection, operator controls, and three admission dimensions remain in place. The former high-severity defect is corrected: middleware now treats an unavailable or failed member-policy snapshot as terminal before body collection, maps typed failures to a typed endpoint error, and never falls back to a default admission context. Endpoint-side snapshot resolution uses the same fail-closed mapping.

Executed regression evidence proves that a deterministic policy-table failure returns HTTP 500 before the request body is polled, leaks no principal or database detail, and writes no request or attempt rows. The sibling rate-tier tests also exercise profile RPM refusal, requested-token-rate refusal, and the profile concurrency ceiling. The original high finding is closed; the parent has discharged the documentation and broader-test follow-ups. The bounded v76 migration-fixture evidence follow-up remains.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Add three nullable bounded profile ceilings; lock migration checksum and runtime manifest | Migration v77; database_compatibility and build_manifest targets | pass | Additive nullable limits retain inherit semantics. |
| Validate, project, cache profile tiers; honor assignment/default fallback and edits | model_policy.rs profile projection; on_prem_model_policy (11 passed) | pass | Assignment/default fallback, edits, bounds, and invalidation are covered. |
| Use one immutable policy snapshot for early admission and publication; fail closed on snapshot failure | middleware.rs:637-678; endpoints.rs:896-935; on_prem_rate_tiers.rs::failed_policy_snapshot_is_terminal_and_cannot_skip_profile_rate_buckets (HTTP 500, body unpolled, no rows) | pass | Missing service and every snapshot error are terminal; typed mapping is shared. |
| Intersect profile concurrency with user/instance constraints and refuse before request/attempt creation | publication.rs admission transaction; on_prem_rate_tiers.rs::profile_concurrency_ceiling_two_admits_two_and_rejects_the_third | pass | The ceiling-2 case admits two, refuses the third, and validates request/attempt counts and claim release. |
| Enforce profile RPM and requested-TPS limits; preserve bounded refill behavior | on_prem_rate_tiers.rs::profile_requests_per_minute_burst_is_refused_before_claim_or_publication; ::profile_requested_tokens_per_second_refusal_rolls_back_and_releases_claim; token_rate unit tests | pass | RPM returns 429 with principal scope, Retry-After and the stable refusal code; TPS refusal releases the claim and writes no request/attempt rows. |
| Profile admin form and CLI expose ceilings; mutations use existing audit/version controls | admin render and runtime CLI projection; on_prem_admin_ui | partial | Production projection is present; the earlier focused edit case did not assert rate-field round-trip specifically. |
| Refusals do not create request/attempt rows or affect provider state | M012 terminal-snapshot regression and rate/concurrency refusal tests | pass | Row counts and claim release are asserted. No profile-tier test directly inspects account health/backoff. |
| Default fallback, differing member tiers, no-tier compatibility, and no per-model tier | on_prem_model_policy.rs; budget tests; ProfileRateTier projection | partial | Fallback and edits are covered; no single test compares two profiles under identical load across all three dimensions. No per-model field exists. |
| Operator/API docs and guards | deployment/API docs, named budget-window/plan-bundle guards (11 passed), and parent-applied architecture overview/routing deep-dive enforcement explanation | partial | The parent added the plan-required enforcement explanation to architecture/overview.md §13 and architecture/deep-dive-routing.md §Ownership using the text recorded in §9a. | 
| Fresh/populated upgrade compatibility | database_compatibility (15 passed, populated v74→v80); build_manifest (4 passed) | partial | The chain is covered, but a dedicated v76 starting fixture is absent. |
| Process-local reset, fairness baseline, and four-window vocabulary | token_rate and admission_fairness unit tests; docs and vocabulary guard | partial | Bucket bounds/refill and reset semantics are documented; no profile-specific restart test was run. |

## 3. Production implementation evidence

- Migration v77 adds the three nullable bounded ceilings; profile CRUD, validation, revisioned snapshot projection, default fallback, dashboard, and CLI surfaces are implemented as described in the source plan.
- Middleware resolves the policy once before body collection. A missing policy service returns Internal immediately; UserUnavailable maps to PrincipalChanged; InvalidPolicyInput, PreferredModelDenied, DefaultProfileNotFound, and Database errors map to Internal. The middleware returns a fixed, secret-free 'Member policy unavailable' response and does not collect the body. Endpoint fallback resolution uses the same typed fail-closed mapping.
- The regression in rust/tests/on_prem_rate_tiers.rs renames policy_profiles to induce a deterministic snapshot failure, then checks HTTP 500, no body poll, redaction, and zero request/attempt rows.
- The profile ceilings continue through the immutable admission facts to the publication concurrency check; RPM and requested-TPS refusals use the existing bounded process-local buckets. No new durable rate counter, per-model tier, or configuration leaf was introduced.

## 4. Verification executed

### Commands run

The following focused commands and results were executed by the implementation/corrective verification and supplied for this closure update. This record-only pass did not rerun them. Rust test commands were serial.

```bash
cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_model_policy -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_plans -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib token_rate:: -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib admission_fairness:: -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_rate_tiers -- --test-threads=1
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
uv run pytest tests/tooling/test_budget_window_vocabulary.py tests/tooling/test_plan_bundle_vocabulary.py -q --tb=short
```

### Results

- on_prem_rate_tiers: 4 passed, 0 failed. This includes the three profile RPM/TPS/concurrency cases and the terminal snapshot-failure regression.
- on_prem_budgets: 42 passed; on_prem_model_policy: 11 passed; on_prem_plans: 15 passed; on_prem_admin_ui: 22 passed in the current corrective verification; database_compatibility: 15 passed; build_manifest: 4 passed; coordinator_publication: 19 passed.
- token_rate unit tests: 4 passed; admission_fairness unit tests: 8 passed; the two named tooling guards: 11 passed.
- Formatting check and both default/no-default Clippy commands exited 0; no-default-features workspace check exited 0.
- An earlier admin-UI run had an unrelated HTTP 400 because another EggPool instance answered the process-global control-socket reload; the affected test was rerun successfully, and the current focused UI target reports 22 passed.
### Parent-verified full matrix

### Commands run

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
~~~

### Results

- `cargo fmt --all -- --check`: exit 0.
- Strict workspace Clippy, default features: exit 0.
- Strict workspace Clippy, `--no-default-features`: exit 0.
- Workspace `cargo check --no-default-features`: exit 0.
- Full serial workspace suite (`--no-fail-fast -- --test-threads=1`): exit 0; 109 test-result lines; 1661 passed, 0 failed, 2 ignored.
- Tooling suite (`uv run pytest tests/tooling/ -q --tb=short`): exit 0; 384 passed, 1 skipped.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0; 91 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: exit 0; All checks passed!
- `uv run pyright scripts/`: exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run python scripts/validate_release_docs.py`: exit 0; `{"docs_checked": 7, "production_release": "published 0.8.3", "python_reference": "historical external artifacts", "status": "pass", "targets": ["linux-aarch64","linux-x86_64","macos-arm64"], "version": "0.8.3"}`.

## 5. Invariant review

- Profile ceilings remain admission controls and do not affect routing rank, provider health, or backoff. A concurrency refusal is checked in the existing publication transaction; the profile cap-of-two test verifies two admissions and a refused third with the expected row and claim state.
- Profile, user-rule, and instance ceilings continue to intersect; the effective member snapshot is passed into publication rather than re-resolved for middleware rate admission.
- The default profile remains a fallback only for an unassigned member. Rate buckets are bounded process-local state; concurrency remains represented by durable active reservations. There is no per-model tier or durable rate counter.
- The one-snapshot invariant is now preserved on the failure path: a missing or errored snapshot is terminal before body collection, and a later endpoint retry cannot turn that refusal into admission.

## 6. Failure and recovery review

- The deterministic failed-snapshot regression verifies a terminal HTTP 500 before request-body polling; its refusal body contains no member id, table name, SQLite detail, or fixture secret, and no durable request or attempt is written.
- RPM and requested-TPS refusal tests verify their typed refusal behavior, zero request/attempt rows, and claim release. The concurrency test verifies two active reservations, refusal of the third, and release of the refused claim.
- Existing cancellation, settlement, and restart behavior remains owned by the existing lifecycle paths. No new M012-specific process-restart test is claimed.

## 7. Migration and compatibility review

Migration v77 is append-only, adds nullable bounded columns, and relies on the existing profile revision triggers. Fresh database migration/idempotence, the populated v74→v80 upgrade, and the manifest/checksum target passed. Existing null values mean inherit. The exact v76 starting point requested by the implementation plan is not isolated in a dedicated fixture. No down migration or rollback path is claimed; the database migration sequence is forward-only.

## 8. Security review

Rate values are bounded at both SQL and Rust validation layers. The operator UI uses the existing browser-session/CSRF and profile-version controls; CLI profile listing emits the ceilings, not credentials. No secret, request body, or member credential is introduced by the tier. Bucket principal state is bounded. The former snapshot inconsistency was a policy-enforcement gap under transient store error; the corrective makes it terminal before body collection, so that failure mode no longer remains open.

## 9. Documentation and operations

`docs/deployment.md` documents v77, all three ceilings and bounds, the default-profile fallback, rule/instance intersection, RPM/TPS behavior, HTTP 429, process-local reset, and absence of per-model tiers. `docs/api-reference.md` records the refusal codes. `CHANGELOG.md` has the M012 v77 entry, and `AGENTS.md` already records immutable migrations through v80. The named tooling guards pass. The parent added the plan-required ceiling-enforcement explanation to architecture/overview.md §13 and architecture/deep-dive-routing.md §Ownership using the text recorded in §9a.

### 9a. Documentation deltas

The parent session applied the exact documentation additions below to architecture/overview.md §13 and architecture/deep-dive-routing.md §Ownership. This worker did not edit those architecture files. The applied explanation is a documentation correction, not a change to admission behavior:

- In architecture/overview.md §13, immediately after the sentence ending 'See Routing and quota (deep-dive-routing.md) for enforcement.':

These ceilings constrain admission, not route ranking: concurrency is intersected with existing member rules and the instance ceiling at publication; requests-per-minute and requested-tokens-per-second use bounded process-local buckets that reset on restart. Rate refusals happen before provider submission and do not alter candidate scores, provider health, or backoff.

- In architecture/deep-dive-routing.md, immediately after the downstream per-user model-authorization paragraph in §Ownership:

Profile rate ceilings are downstream admission controls, not inputs to RoutingRouter. Publication intersects the profile concurrency ceiling with the matching member rule and instance ceiling; the requests-per-minute bucket also intersects the configured per-principal rate, while the requested-tokens-per-second bucket charges the conservative worst-case proof. The rate buckets are process-local and reset on restart. Refusals do not change routing score, provider health, or account backoff.

The parent applied both additions in the same change set; this worker did not edit architecture or documentation files.

## 10. Unresolved findings

The original high-severity snapshot fail-open finding is resolved. One bounded migration-evidence follow-up remains:

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | No dedicated migration fixture starts at v76. | The requested exact starting point is not independently demonstrated; populated v74→v80 and fresh migration paths pass. | Add a v76 fixture if future migration changes touch this path; otherwise retain the broader upgrade evidence. |

No critical or high-severity finding remains.

## 11. Roadmap disposition

M012 is closed: the fail-open snapshot mismatch that blocked closure has been corrected and its regression executed. The parent-verified full workspace serial and tooling suites in §4 are green, and the plan-required architecture explanation has been applied. The v76 fixture remains a bounded evidence follow-up; it does not leave the corrected policy-admission path open. The parent also reconciled plans/registry.md and the roadmap section-12 cell in the same change set.

## 12. Registry updates

The parent session reconciled plans/registry.md and the roadmap section-12 cell in the same change set. This worker edited neither shared file.
