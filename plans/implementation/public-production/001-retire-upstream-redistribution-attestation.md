# Public Production Milestone 1 — Retire upstream redistribution attestation

Status: implemented

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-1--retire-upstream-redistribution-attestation`
- `plans/subsystems/public-production-roadmap.md#4-current-state`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariant 13 (profile separation and fail-closed exposure) remains; its attestation wording is amended on ADR-0041 acceptance.
- `plans/000-long-term-specification.md#1-product-definition` — local canonical default and explicit public opt-in.
- `plans/000-long-term-specification.md#6-non-goals` — no legal/compliance adjudication by the runtime.

Applicable ADRs:

- Proposed: `plans/adrs/ADR-0041-retire-upstream-redistribution-attestation.md` — acceptance is the blocking gate and supersedes ADR-0013 decision 3.
- Accepted: `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md` — decisions 1, 2, and 4-7 remain in force; decision 3 is superseded on ADR-0041 acceptance.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — one-release tolerant-retirement precedent.

Primary class: invariant

## 1. Objective

Remove `redistribution_approved` as an unverifiable legal self-attestation from public-profile prerequisites and routing eligibility, replace the prerequisite with a concrete "at least one enabled upstream account" check, make member personal-upstream accounts eligible under their real fences, and retire the configuration key with one release of tolerant parsing plus a bounded notice before the following release rejects it. Stop claiming the software enforces upstream redistribution permission; state that upstream terms compliance is the operator's responsibility.

## 2. Why this milestone is blocked

ADR-0041 is proposed. It supersedes ADR-0013 decision 3 and amends canonical specification/terminology/roadmap wording, so implementation must not start until maintainers accept it. Once accepted, this plan is ready: the current behavior and every owner are identified, no schema or external service is involved, and the compatibility boundary is the accepted one-release tolerance rule.

## 3. Current implementation evidence

- `rust/src/config.rs` defines `AccountConfig.redistribution_approved: bool` with default `false` and includes it in serialized config; unknown keys are denied under the account config.
- `rust/src/deployment.rs` defines `REDISTRIBUTION_APPROVAL_PREREQUISITE`, counts enabled+attested accounts in `attested_account_count`, and requires a non-zero count for both `public-invited` and `public-paid`. Refusal text names `redistribution_approved = true`.
- `rust/src/routing/eligibility.rs` sets `require_redistribution_approval = config.deployment_profile().is_operator_public()` and excludes an unattested account with reason `redistribution_unattested`.
- `rust/src/accounts/registry.rs` carries the flag in the account identity snapshot; `rust/src/server/dashboard/routes.rs` counts attested accounts; `rust/src/config_reload_policy.rs` classifies the `accounts.<id>.redistribution_approved` suffix as `RestartRequired`.
- **Defect:** `rust/src/operations/config_mutation.rs::personal_account_text` and `install_personal_account_files`, called from `rust/src/personal_upstream.rs`, append a member account without setting this flag. Under an operator-public profile the installed account is excluded as `redistribution_unattested`.
- Tests and guards pin the present behavior: `rust/tests/account_attestation.rs`, tests inside `rust/src/deployment.rs`, and `tests/tooling/test_deployment_profile_vocabulary.py`. The historical `public-deployment` M004 plan/closure remain records of what was implemented and are not edited.
- `rust/src/deployment.rs` has no separate "at least one enabled account" prerequisite; an account with `enabled = true` and no attestation currently fails startup on a public profile, while a disabled attested account does not count.

## 4. Invariants that must not regress

- `local` and `inherit` profiles are unchanged: no new profile gate, no requirement for exposure, registration, billing, or an enabled account beyond existing config validation.
- Operator-public profiles remain explicit opt-in and fail closed on missing factual prerequisites. Only the attestation requirement is removed; configuration validation, credential resolution, and all other prerequisite checks remain.
- No new legal/compliance attestation replaces the retired field, and no runtime diagnostic claims upstream permission has been verified.
- Existing concrete fences stay intact: enabled account, credential resolution, personal-account binding and grants, model policy, plan/authorization, budgets, rate limits, health, quota, settlement, and public disclosure.
- The retirement tolerance period accepts a well-typed boolean but never reads it; a malformed value remains a configuration error. The notice is bounded, secret-free, and names the key and future removal boundary.
- No schema migration, public route, public figure, response shape, or dependency change.

## 5. Scope

### In scope

- Configuration field retirement lifecycle: tolerant parse/ignore with one bounded notice in the first release; removal from the model and unknown-key rejection in the next release as documented by the notice.
- Replacing both public-profile prerequisite checks with an enabled-account count/refusal naming the enabled-account condition.
- Removing attestation from routing eligibility, account registry, dashboard counts/filtering, reload policy, docs, examples, tests, and guards.
- Making member personal-account installation eligible under public profiles when its real gates pass.
- Applying ADR-0041's canonical wording amendments on acceptance and updating the retirement guard coverage.

### Explicitly out of scope

- Any new operator compliance/consent record, legal acknowledgement, provider allowlist, or upstream-terms verification.
- Changing personal-upstream grants, bindings, config-file write semantics, or multi-instance self-service refusal (that refusal is Milestone 7).
- Changing public-profile prerequisite checks other than the attestation condition.
- Changing plan, budget, billing, quota, health, routing algorithm, wire, or public-site behavior.
- Editing closed closure records, historical plans, or accepted ADR text; canonical docs are amended only for ADR-0041 acceptance.

## 6. Required production changes

- Remove `require_redistribution_approval` and the `redistribution_unattested` exclusion from `rust/src/routing/eligibility.rs`; eligibility selection continues to apply every other predicate in its existing order and with existing reasons.
- Replace `attested_account_count`/the attestation prerequisite in `rust/src/deployment.rs` with an enabled-account check (enabled accounts with resolved config; disabled accounts do not count). Keep the fail-closed refusal shape and name the missing enabled-account configuration condition; both operator-public profiles use the same factual check.
- Remove the attestation field from `AccountIdentity` in `rust/src/accounts/registry.rs` and from dashboard counts/filters in `rust/src/server/dashboard/routes.rs`; use existing enabled-account information if a count is rendered, without introducing a new public/operator claim.
- Retire `redistribution_approved` from `rust/src/config.rs`: during the tolerance release accept the bool under the account config, ignore it, and emit one bounded notice through startup and `check-config` naming the key and next-release rejection. Remove it from serialization/defaults/templates and from `rust/src/config_reload_policy.rs` once the tolerant path is in place (the retired key must not be classified as a live/restart field). Plan the removal release as the follow-up change described by the notice; do not silently reject the key in the same release that starts the tolerance.
- Update `rust/src/operations/config_mutation.rs` only if needed so prepared personal-account text carries no obsolete key; the personal path must produce an ordinary enabled account without any attestation field.
- Update tests and guards:
  - `rust/tests/account_attestation.rs` and `rust/src/deployment.rs` tests: unattested enabled account starts both public profiles; zero enabled accounts fails; disabled-only fails; valid attested configs remain accepted during tolerance and the value is ignored; malformed bool fails.
  - Eligibility tests: no `redistribution_unattested`; personal account installed through `rust/src/personal_upstream.rs` is selectable on a public profile when grants, bindings, credential, model policy, and capacity allow; disabled/uncredentialed/non-granted accounts remain excluded for their existing reasons.
  - `tests/tooling/test_deployment_profile_vocabulary.py`: replace assertions that require the field with assertions for its retirement/tolerance, the enabled-account prerequisite, absence of the eligibility reason, and updated reload policy. Add a guard that the configuration example and deployment docs do not present attestation as a runtime requirement.
- Update configuration examples and operator documentation to state the operator's upstream-terms responsibility plainly and to list enabled accounts as the factual public prerequisite. Keep the configuration comment free of legal advice beyond that responsibility statement.

## 7. Ordered work packages

### Work package A — ADR acceptance and canonical wording

Intent: make the decision effective without rewriting history.

Required changes:

- On ADR-0041 acceptance, apply exactly the amendment described there to `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, and active roadmap current-state wording in `plans/subsystems/public-deployment-roadmap.md` if it still states per-account attestation as current behavior. Leave ADR-0013 and historical records untouched; note decision 3 supersession in the new ADR only.
- Do not begin code changes before acceptance; record the acceptance evidence in the implementation handoff/closure.

Acceptance evidence: accepted ADR-0041 status, canonical diff matches its decision, no historical closure or accepted ADR rewritten.

### Work package B — Deployment prerequisite and eligibility

Intent: remove the legal self-assertion from runtime decisions while keeping concrete fail-closed gates.

Required changes:

- Replace the prerequisite in `rust/src/deployment.rs` with the enabled-account check for `public-invited` and `public-paid`; update refusal type/message and all tests.
- Remove the attestation predicate/reason from `rust/src/routing/eligibility.rs`; verify no selection path forks or relies on it.
- Remove the registry field and dashboard attestation filter/count references; preserve console account listing/count behavior with factual fields only.

Acceptance evidence: focused deployment/eligibility tests show unattested enabled success, zero/disabled refusal, malformed error, and unchanged exclusion reasons for every remaining gate. No source reference remains to `require_redistribution_approval` or `redistribution_unattested`.

### Work package C — Tolerance window for the retired key

Intent: avoid a silent upgrade break without keeping a meaningless runtime value.

Required changes:

- Keep parsing of `redistribution_approved` as bool in the tolerance release; ignore its value; ensure serialization, defaults, config examples, and reload policy no longer expose it as an active field.
- Emit one bounded startup and `eggpool check-config` notice naming the retired key and the subsequent release that will reject it. Reuse the ADR-0038 retirement-notice pattern; no per-account names, secrets, or legal claims.
- Add a guard/test that a config containing the key loads without changing eligibility and produces exactly the bounded notice; a non-bool value still fails config parsing.
- Document that removing the field in the next release turns it into a normal unknown-field error.

Acceptance evidence: tolerance test passes; notice assertion checks single occurrence/secret-free/next-release boundary; config schema/coverage guard reflects the retired key state.

### Work package D — Personal accounts, docs, guards, and full verification

Intent: close the live defect and leave no misleading documentation.

Required changes:

- Add an integration/unit regression that installs a personal account on a public profile via the existing config-mutation path and confirms its eligibility only when its grant/binding/credential/policy gates pass.
- Update `rust/config.example.toml`, `docs/deployment.md`, `docs/configuration.md` (if it mentions the leaf), `architecture/deep-dive-deployment.md`, `architecture/deep-dive-routing.md`, and `AGENTS.md` only where they describe the retired attestation or reload suffix. State operator responsibility for upstream terms.
- Update `tests/tooling/test_deployment_profile_vocabulary.py` and any other guard found by searching the repository for the retired identifiers. Run the full matrix.

Acceptance evidence: tests/guards pass; documentation grep finds no claim that the runtime verifies redistribution permission; full verification commands below are recorded with exact results.

## 8. Failure, cancellation, restart, contention semantics

- Missing enabled accounts fail startup for both operator-public profiles before serving; local/inherit remain unaffected.
- A malformed retired boolean fails config parsing; a valid retired boolean is ignored and produces one notice per startup/check invocation, not per request.
- Retirement notices go through the existing bounded startup/check-config channel; no new persistent state, no retry, and no request-path work.
- No schema, transaction, lock, or background task is added. Restart behavior is solely config parsing and prerequisite evaluation; reload classification has the key removed and new leaves are not added.
- In a multi-instance deployment, the rule is identical on every node when nodes share equivalent config; config replication remains operator-owned (Milestone 7). Personal self-service remains unavailable there by cluster mode.

## 9. Compatibility and migration

- **Schema:** none; v87 unchanged.
- **Config:** existing files with `redistribution_approved` load in the tolerance release and ignore the value; the following release rejects it as unknown. Existing public configs with an enabled account start without the field; existing local configs behave as before. Remove the field from the example/template.
- **Eligibility:** unattested enabled accounts become selectable under public profiles; disabled/uncredentialed/ungranted/personal-unbound accounts are still excluded for their real reasons. No public API response shape changes; internal selection reason `redistribution_unattested` disappears.
- **Docs/canonical:** ADR-0041 acceptance updates canonical wording; old ADR-0013/004/closure records stay as history. No rollback/backward behavior beyond the announced tolerance release.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --test account_attestation -- --test-threads=1` (updated for retirement).
- `cargo test --manifest-path rust/Cargo.toml -p eggpool --lib deployment:: -- --test-threads=1` and focused eligibility config tests under `routing::eligibility` (or the crate's actual lib target).
- A new/updated personal-upstream eligibility test under `rust/tests/` exercising `personal_upstream.rs`/config mutation on a public profile.
- Config tolerance tests for valid bool, malformed bool, notice count, and next-release documentation guard.
- `uv run pytest tests/tooling/test_deployment_profile_vocabulary.py tests/tooling/test_milestone_identifiers.py tests/tooling/test_plan_status_consistency.py -q --tb=short`.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
git diff --check
~~~

Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `docs/deployment.md`, `docs/configuration.md`, `rust/config.example.toml` — enabled-account prerequisite, retired key notice/compatibility, operator responsibility for upstream terms.
- `architecture/deep-dive-deployment.md`, `architecture/deep-dive-routing.md` — current prerequisite and eligibility behavior; remove attestation claims.
- `AGENTS.md` — remove the account attestation suffix convention if still present; keep concrete public-profile and fail-closed guidance.
- Canonical docs `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md` — only the ADR-0041 acceptance amendments.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, implementation plan status/closure record on completion. Do not edit historical closed records.

## 13. Acceptance criteria

- Both operator-public profiles start with at least one enabled, unattested account and fail closed when no enabled account exists. Refusal names the enabled-account condition.
- `redistribution_approved` no longer affects eligibility, startup, registry identity, dashboard counts, or reload classification; `redistribution_unattested` is gone.
- During the tolerance release, a valid boolean key is ignored and produces one bounded secret-free notice naming the key and next-release rejection; malformed bool still errors. The notice boundary is documented and guarded.
- Member personal-upstream accounts installed through the shipped path are eligible under public profiles when grants/bindings/credentials/policy allow, and remain excluded when those real gates fail.
- No new attestation/compliance field, provider allowlist, or legal adjudication is introduced.
- Docs state operator responsibility; guards/tests updated; no schema/migration change; local/inherit unchanged.
- Default/no-default formatting, strict Clippy, full serial suite, focused tests, tooling guards, release-doc validation, and `git diff --check` pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- ADR-0041 is not accepted, or acceptance changes its supersession scope;
- a change would remove a concrete prerequisite other than attestation or would let a public profile start with zero enabled accounts;
- a proposed fix introduces a replacement attestation, legal prompt, allowlist, or compliance claim;
- the tolerant key path cannot remain secret-free/bounded or would alter normal unknown-key behavior in the same release;
- personal-account eligibility would bypass grants, bindings, credentials, model policy, or budgets;
- implementation requires a schema migration, new route, new public field, or edits to historical closure records.

## 15. Closure evidence required

- Accepted ADR-0041 reference and canonical doc amendment summary.
- Diff evidence that `require_redistribution_approval`, `redistribution_unattested`, and attestation dashboard/config decisions are removed and replaced by enabled-account logic.
- Test results for public-invited/public-paid prerequisites, disabled/unattested matrix, eligibility gates, personal account eligibility, and tolerance notice.
- Guard/test diff proving the deployment vocabulary guard asserts the retired contract.
- Commands run and results (local vs CI truthfully), documentation references, and confirmation no migration added.
- Final plan status, roadmap row, registry row, and closure record; no rewrite of ADR-0013 or historical records.

## 16. Handoff notes

Follow ADR-0041 exactly; the boolean must be retired rather than repurposed. Search the entire tree for `redistribution_approved`, `attested_account_count`, `REDISTRIBUTION_APPROVAL_PREREQUISITE`, `redistribution_unattested`, and `require_redistribution_approval` before finishing; tests and guards may mention the retired name only for tolerance/retirement coverage. Keep the operator responsibility statement factual and short; do not add legal advice. The tolerance release and removal release are intentionally separate; implement the tolerance path and its notice, and record the removal boundary for the next release rather than deleting the parser in the same change. Do not edit closed closure records; update active roadmap/current-state prose only where ADR acceptance requires it.
