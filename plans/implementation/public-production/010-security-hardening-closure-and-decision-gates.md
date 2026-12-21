# Public Production Milestone 10 — Security hardening closure and decision gates

Status: implemented

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-10--security-hardening-closure-and-decision-gates`
- `plans/subsystems/public-production-roadmap.md#4-current-state`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 8 (secret-free diagnostics) and 11–12 (single-instance authority and identity-bound policy/accounting).
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative` — security hardening owns its named surfaces; this milestone does not take over session, CSRF, personal-upstream, provider-transport, installer, or dashboard ownership.
- `plans/000-long-term-specification.md#6-non-goals` — no new security product or architecture outside the accepted security decisions.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0001-binary-first-quick-install-authority.md` — installer dependency and verification authority; the blocked release-artifact signature authority must not weaken it.
- Accepted: `plans/adrs/ADR-0004-browser-session-csrf-delivery-and-account-scoped-sign-in-throttling.md` — session, CSRF, and sign-in throttling behavior stays unchanged.
- Accepted: `plans/adrs/ADR-0010-personal-upstream-account-custody.md` — personal-upstream secrets and bindings stay unchanged.
- Accepted: `plans/adrs/ADR-0011-configuration-secret-wrapper-rust-api.md` — the authorized source-level secret wrapper for credential memory hygiene; TOML and runtime contracts stay unchanged.
- No accepted ADR currently authorizes release-artifact signing, key custody, or vendoring a patched `russh`/removing default SSH; those decisions stay blocked.

Primary class: invariant

## 1. Objective

Verify the implemented security-hardening milestones — `security-hardening` M001, `security-hardening` M002, `security-hardening` M003, `security-hardening` M004, `security-hardening` M005, `security-hardening` M007, and `security-hardening` M009 — against their own acceptance criteria, close the milestones whose production implementation and executed evidence truly pass, and record crisp decision inputs for the still-blocked `security-hardening` M006 (release-artifact signature authority) and `security-hardening` M008 (`russh` advisory resolution).

This is a verification and closure milestone, not a new security feature milestone. It must not bypass a blocker, extend an advisory exception, present a checksum-only mechanism as equivalent to a signature, or rewrite a historical closure record.

## 2. Why this milestone is ready

No hard dependency blocks it. The seven implemented milestones have active implementation plans under `plans/implementation/security-hardening/` and their code surfaces are present at this baseline; the `security-hardening` roadmap is active with those seven milestones marked active and `security-hardening` M006 and `security-hardening` M008 marked blocked. No closure record exists yet under `plans/closure/security-hardening/`, so the verification work can begin now.

Operational dependency for one milestone: `security-hardening` M007 requires a disposable Linux systemd host for the service-unit start evidence. The repository-side unit comparison guard, HTML response-header checks, and configuration tests can run locally, but they are not a substitute for a service start. The other six implemented milestones can be verified with local/CI tests and guards.

The blocked milestones remain decision-gated, not ready: `security-hardening` M006 needs an accepted signature-authority ADR and signing-key custody; `security-hardening` M008 needs an Eggress release permitting `russh >=0.65`, or an accepted ADR for vendoring a patched `russh` or removing the default `ssh` feature. This milestone makes their decision inputs current and explicit; it does not unblock them.

## 3. Current implementation evidence

- The `security-hardening` roadmap is active. Its milestone table marks `security-hardening` M001, `security-hardening` M002, `security-hardening` M003, `security-hardening` M004, `security-hardening` M005, `security-hardening` M007, and `security-hardening` M009 as active, and `security-hardening` M006 and `security-hardening` M008 as blocked. The seven implementation plans are present and carry the active status; none has a closure record.
- Implemented surfaces named by the security plans are present: cookie and browser-state header exclusion in `rust/src/server/inference.rs` and `rust/src/coordinator/attempt.rs`; reserved/inert configuration warnings and secret-bearing-file checks in `rust/src/config.rs`; the durable security-event store and administrator-only view in `rust/src/security_events.rs` and its migration; the credential scope gate in `rust/src/server/middleware.rs` and `rust/src/identity.rs`; workflow hygiene coverage in `tests/tooling/test_workflow_hygiene.py`; baseline HTML security headers in `rust/src/server/dashboard/response.rs` and `rust/src/server/auth.rs`; credential-wrapper fields with redacted `Debug` and `zeroize` in `rust/src/config.rs`; and the hardened production service unit in `deploy/eggpool.service` with its renderer in `rust/src/operations/deploy.rs`.
- The security plans' own focused verification gives the closure scope. The repository has focused targets for the cookie exclusion, configuration warnings, authentication events, scope enforcement, workflow hygiene, service-unit/header hardening, and credential wrapper; the full serial suite and tooling suite remain the final gates.
- `deny.toml` currently carries explicit, expiring advisory exceptions for the pinned stack: `RUSTSEC-2023-0071` for the transitive `rsa 0.10.0-rc.18` reachable through Eggress 1.0.12's SSH/\`russh 0.62.7\` stack, `RUSTSEC-2026-0492` for `russh` 0.62.7 (fixed in 0.63.1), and `RUSTSEC-2026-0495` for `russh` 0.62.7 (fixed in 0.65.0). The comments require re-review on any Eggress/\`russh\`/ssh-key change and no later than 2026-12-31. Eggress 1.0.12 is the pinned release and resolves `russh` 0.62.7.
- `plans/implementation/security-hardening/006-release-artifact-signature-authority.md` is blocked on the signature-authority ADR and signing-key custody; it explicitly rejects treating a checksum-only mechanism as equivalent.
- `plans/implementation/security-hardening/008-russh-advisory-resolution.md` is blocked on an Eggress release permitting `russh >=0.65`, or an accepted ADR for vendoring a patched 0.62.x line, or an accepted ADR for removing the default `ssh` feature. No advisory exception is an acceptable resolution path.
- No closure record exists for any `security-hardening` milestone at this baseline. The `security-hardening` roadmap remains active because `security-hardening` M006 and `security-hardening` M008 stay blocked.

## 4. Invariants that must not regress

- A closure record is written only after its milestone's acceptance criteria and required evidence have actually been executed. Compilation, formatting, or source inspection alone never closes a milestone. A missing or failed required check is recorded as `not run`, `partial`, or `fail`, not converted into a pass.
- No closed disposition is recorded while an unresolved `critical` or `high` finding exists, while a named corrective plan remains open, or while an acceptance criterion is unmet. No `critical` or `high` finding is downgraded to avoid blocking closure.
- A closure record's requirement-to-evidence matrix states exactly what the evidence proves. A partial check is marked `partial` with the unsupported part named; a command that was not run is marked `not run`; local, CI, and disposable-host results are labelled as such.
- No advisory exception is added, extended, or removed without an actual resolution. `security-hardening` M008 stays blocked unless an Eggress release permits `russh >=0.65`, or an accepted ADR selects vendoring a patched line or removing the default `ssh` feature. `RUSTSEC-2026-0492`, `RUSTSEC-2026-0495`, and `RUSTSEC-2023-0071` are not silently bypassed, and the expiry date is not extended as a closure convenience.
- No checksum-only mechanism is presented as release-artifact signature authority. `security-hardening` M006 remains blocked until an accepted ADR fixes the signature mechanism, key custody, rotation, and installer/update behavior, and signing-key provisioning exists in the release environment.
- No security event, closure record, diagnostic, log, or evidence artifact contains a credential, token, prompt, request body, raw IP address, or username. Secret material is redacted before evidence is written; a test that proves redaction uses obvious test material, never a real secret.
- No historical closure record is rewritten. A factual correction or a later reopen is a new corrective plan/closure record, not an edit to a closed historical record. Closed milestones in other roadmaps keep their scope.
- The production service-unit hardening comparison guard, header coverage on every HTML path, absence of headers on JSON, and existing `no-store` behavior remain as shipped. `security-hardening` M007 is not marked closed without the disposable-host systemd start qualification; unit text on macOS is not a start.
- `security-hardening` M002's inert warnings, `security-hardening` M003's metadata-only bounded event store, `security-hardening` M004's scope gate, `security-hardening` M005's immutable workflow pins and least-privilege permissions, and `security-hardening` M009's credential memory hygiene stay compatible with the accepted decisions and the existing protocol/configuration contracts.
- No runtime, schema, configuration, protocol, dependency, or installer behavior changes except a narrowly scoped corrective fix required to pass an existing acceptance criterion, and such a fix must follow a separately registered corrective plan and its verification gates.

## 5. Scope

### In scope

- Re-read the acceptance criteria, required tests, and closure-evidence sections of the plans for `security-hardening` M001, `security-hardening` M002, `security-hardening` M003, `security-hardening` M004, `security-hardening` M005, `security-hardening` M007, and `security-hardening` M009; run their focused tests/guards and the common full gates; record an executed requirement-to-evidence matrix for each.
- Verify and, where the executed evidence passes, close `security-hardening` M001, `security-hardening` M002, `security-hardening` M003, `security-hardening` M004, `security-hardening` M005, `security-hardening` M007, and `security-hardening` M009 with closure records, roadmap updates, implementation-plan terminal status, and registry updates.
- Record the current decision inputs for the blocked `security-hardening` M006 and `security-hardening` M008, including the options, rejected shortcuts, operational prerequisites, and exact advisory/release facts, without implementing or waiving either.
- Update `architecture/` and operator documentation only where the verified behavior or qualification status requires it to stay accurate; add no new security promise beyond executed evidence.
- Run full default/no-default check, strict Clippy, serial workspace suite, tooling guards, release-doc validation where relevant, and advisory/dependency-policy checks; record exact results.

### Explicitly out of scope

- Implementing release-artifact signing, choosing a signature algorithm/key custody scheme, provisioning signing keys, or changing installer/update behavior for `security-hardening` M006 before an accepted ADR.
- Updating Eggress, vendoring a patched `russh`, removing the default `ssh` feature, or altering the advisory policy for `security-hardening` M008 without an accepted decision; no new `deny.toml` ignore or expiry extension.
- Adding new security features beyond the acceptance criteria of the implemented milestones; adding new access logs, Host validation, CORS, or access-control policy not already scoped.
- Rewriting closed milestones, closure records, or accepted ADRs in other subsystems; reopening unrelated scope.
- Changing the production service unit's intentional hardening set, weakening any guard, or suppressing a failing test.
- Publishing a security guarantee beyond the evidence or treating a local macOS test as a Linux systemd service start.

## 6. Required production changes

No shipped runtime behavior change is required by this milestone as scoped. The required changes are verification evidence, closure/decision records, and any narrowly scoped corrective plan if verification finds a defect:

- **Executed verification matrix.** For each implemented `security-hardening` milestone, run every focused target and guard named in its own plan, plus the common full gates. Record the exact command, environment (local/CI/disposable Linux host), pass/fail/skipped counts, and the acceptance criterion it supports. Do not claim commands not run.
- **Closure records.** For each milestone whose evidence passes, write `plans/closure/security-hardening/NNN-status.md` using the required closure template, with the requirement-to-evidence matrix, production implementation evidence, exact commands/results, invariant review, failure/recovery review, migration/compatibility review, secret-free security review, documentation, unresolved findings, roadmap disposition, and registry updates. Set the implementation plan header to its terminal status in the same commit, and update the `security-hardening` roadmap §12 row/status and `plans/registry.md`.
- **Decision briefs for blocked milestones.** Record current, secret-free decision inputs for `security-hardening` M006 and `security-hardening` M008. For `security-hardening` M006: the signature mechanism must verify an artifact independently of the serving origin, preserve ADR-0001's dependency-light installer, define key custody/rotation and installer/update refusal of a modified artifact, and provide no unsigned fallback for new releases unless the ADR defines a transition; checksum-only verification is not equivalent. For `security-hardening` M008: record the exact pinned Eggress/`russh` versions and advisory facts, then the three acceptable paths — an Eggress release permitting `russh >=0.65`, an accepted ADR for vendoring a patched 0.62.x line, or an accepted ADR for removing the default `ssh` feature; no advisory exception is a path.
- **Corrective boundary.** If a required test or guard fails, or a documentation claim overstates the implemented behavior, do not close the milestone. Register a corrective plan under the owning subsystem (or the relevant existing owner) with regression coverage, implement that plan, and re-run verification; do not patch the runtime inside a closure-only change. If the defect is trivial and remains within an existing acceptance criterion, record it explicitly and still run the full required gates.
- **Host evidence for `security-hardening` M007.** Run the systemd unit comparison guard and HTML response-header tests locally, then perform the disposable-host unit/start qualification named by its plan. Record host OS/version, unit renderer/unit comparison result, start outcome, and header checks. If the host is unavailable, `security-hardening` M007 may be marked `conditionally closed` only with the exact missing host evidence, risk, and future evidence named; it is never marked `closed` on unit-text evidence alone.
- **Dependency policy and docs.** Run the advisory/dependency policy commands and record their actual result. Update `architecture/` or operator docs only where verification requires accuracy; do not change `deny.toml` unless an accepted `security-hardening` M008 resolution removes or changes an exception, in which case run the locked release build, dependency-policy check, and full serial suite.

## 7. Ordered work packages

### Work package A — Acceptance inventory and executed verification

Intent: establish exactly what each implemented security milestone requires and what the current code actually passes.

Required changes:

- Read the acceptance criteria, required tests, closure evidence, and verification commands in the security plans for `security-hardening` M001, `security-hardening` M002, `security-hardening` M003, `security-hardening` M004, `security-hardening` M005, `security-hardening` M007, and `security-hardening` M009. Map each acceptance criterion to a test/target/guard or host check.
- Run the focused tests and guards for each milestone and the common full gates. Capture pass/fail/ignored/skipped counts and the exact commands; record any environment limitation. Do not infer a pass from a plan's implementation claim.
- For `security-hardening` M007, separately record repository-side evidence (unit comparison, HTML headers on every HTML path and never on JSON, `no-store`) and whether a disposable Linux systemd host is available for the service-start qualification.

Acceptance evidence: a requirement-to-evidence matrix per milestone with executed command results and no missing required check presented as passed.

### Work package B — Close the passing implemented milestones

Intent: record the verified milestones as closed without overstating evidence.

Required changes:

- For each passing milestone, create its closure record under `plans/closure/security-hardening/` from the required template, including the requirement-to-evidence matrix, production implementation evidence, executed verification, invariant/failure/compatibility/security reviews, documentation references, and unresolved findings.
- Set the source plan's header status to its terminal value (typically `implemented`) in the same commit; update the `security-hardening` roadmap §12 row with the closure link and status and update its current-milestone/header text; register the closure in `plans/registry.md` and keep the registry's active-roadmap row current.
- Keep `security-hardening` M006 and `security-hardening` M008 blocked and visible in the roadmap and registry; the `security-hardening` roadmap stays active while they remain blocked. Apply closure-record, roadmap, and registry updates atomically in the same commit per the closure template.

Acceptance evidence: every passing milestone has a closure record backed by executed evidence; plan/roadmap/registry agree; no stale active status remains; blocked milestones remain visible and unwaived.

### Work package C — `security-hardening` M007 service-unit evidence

Intent: obtain the one operational evidence item that local tests cannot supply.

Required changes:

- On a disposable Linux host, render/compare the production unit, verify the intentional hardening differences, start the service under systemd, and verify the baseline HTML security headers, their absence on JSON, and the existing `no-store` behavior as required by the plan.
- Record the host OS/version, command, unit comparison result, start result, and header results. If no host is available, record the milestone as `conditionally closed` with exact missing evidence and future host qualification, or leave it open; never mark it closed from macOS unit text.

Acceptance evidence: either a closed record with disposable-host systemd start evidence and header checks, or a conditionally closed record naming the exact missing host evidence, risk, and future qualification; no unsupported closure claim.

### Work package D — Blocked decision inputs for `security-hardening` M006 and `security-hardening` M008

Intent: keep the unresolved security decisions honest and give reviewers the exact facts needed to decide.

Required changes:

- Record `security-hardening` M006's required decision scope, constraints, rejected shortcut (checksum-only is not signature authority), installer/update behavior, key custody/rotation questions, and operational signing-key provisioning. Do not implement or choose a mechanism; do not modify installer/update behavior.
- Record `security-hardening` M008's exact pinned versions and advisory facts from `deny.toml`/`Cargo.lock`, the three acceptable paths, and the consequence of each path. Do not add or extend an advisory ignore, do not update dependencies without an accepted path, and do not claim the advisory is resolved.
- Keep the blocked rows in the `security-hardening` roadmap and `plans/registry.md` with the correct blockers; no closure record, no status promotion.

Acceptance evidence: decision briefs contain current, secret-free facts and exact blockers; `security-hardening` M006 and `security-hardening` M008 remain blocked and visible; no dependency/exception/installer behavior changed.

### Work package E — Final gates, documentation, and closure of this milestone

Intent: prove the closure sweep changed only verification/closure records and that all planning state is consistent.

Required changes:

- Run the full default/no-default check, strict Clippy, full serial workspace suite, tooling suite, release-doc validation where relevant, and dependency policy commands. Record exact results; do not conceal any failure.
- Verify the `security-hardening` closure records satisfy the closure template and citation guards, that no closed record carries an unresolved `critical`/`high` finding or names an open corrective plan, and that milestone identifiers and status declarations are consistent.
- Update `architecture/` or operator docs only for verified accuracy; write the closure record for `public-production` M010 with the verified milestone dispositions and the blocked decision gate status; update the `public-production` roadmap §12 and `plans/registry.md` consistently.

Acceptance evidence: final gates pass; all planning guards and consistency checks pass; no runtime/configuration/protocol/dependency change was made except through an accepted, verified decision; blocked gates remain explicit.

## 8. Failure, cancellation, restart, contention semantics

- **Verification failure.** A failing test or guard stops closure for that milestone. Record the command, failure category, and affected acceptance criterion; register a corrective plan or leave the milestone open. Do not weaken the test, skip it, or reclassify it as a pass.
- **Host unavailability.** If the disposable Linux systemd host for `security-hardening` M007 cannot be used, the repository checks may pass but the milestone is not `closed`. Either leave it open or record `conditionally closed` with the exact missing host start evidence, risk, and future evidence; a macOS unit-text check is never service-start evidence.
- **Flaky or environment-dependent test.** Rerun with a synchronized fixture/observable boundary and record the result; do not introduce fixed sleeps or suppress the failure. If it remains intermittent, do not close the milestone on a single green run without attributing the flake.
- **Advisory/dependency gate.** `cargo deny` runs without a new exception. If the advisory gate fails because an exception expired or the resolved graph changed, stop: `security-hardening` M008 remains blocked until an accepted Eggress release/vendoring/no-SSH path resolves it, or a separately approved dependency change is completed with the locked release build and full verification.
- **Secret leak during evidence collection.** If any diagnostic, test output, closure record, or artifact contains a credential, token, prompt, body, raw IP, or username, stop and remove it from the evidence; fix the redaction/test and re-record the result. Do not commit the leaked value.
- **Decision gap / requested feature.** If closing an implemented milestone would require a new mechanism or policy not authorized by its original scope, stop and register a corrective plan or ADR; do not quietly expand the milestone.
- **Restart/contention.** This milestone changes no running production behavior; a verification run interruption leaves no production state to clean up. If a closure-record commit is interrupted, preserve the repository's atomicity by committing the record, plan status, roadmap row, and registry row together; do not leave a closure record in place while the plan says active.

## 9. Compatibility and migration

- No schema migration, configuration leaf, protocol change, or production dependency change is authorized. Verification uses the existing schema and configuration.
- Closed historical records are immutable. New closure records and decision briefs are additive; corrective follow-up uses a new plan under the owning subsystem.
- Closure status changes are limited to the implemented `security-hardening` plans, their roadmap, and `plans/registry.md`. The plan header moves to its terminal value only in the same commit as the closure record and roadmap/registry updates.
- If an accepted `security-hardening` M008 resolution changes the dependency graph, that is a separate implementation with its own accepted decision, locked build, dependency-policy check, and full serial suite; it is not rolled into a closure-only edit.
- Rollback of documentation/closure commits is safe; there is no runtime/schema change to roll back.

## 10. Required tests

- Focused security targets named by the own plans: `coordinator_c013`, `server_transport`, `config` (library tests), `cli_contract`, `server_auth`, `on_prem_sessions`, `on_prem_admin_ui`, `database_compatibility`, `on_prem_identity`, `provider_transport`, and `operations_o009`, as applicable to each milestone's plan.
- Tooling guards: `tests/tooling/test_workflow_hygiene.py` and `tests/tooling/test_release_supply_chain.py`, plus the workflow/unit/header/scope/cookie/inert-setting guards named in the security plans.
- Service-unit and HTTP-header evidence: unit comparison guard, baseline security headers on every HTML path and never on JSON, preserved `no-store`, and a disposable-host systemd start for `security-hardening` M007.
- Credential memory hygiene: secret-wrapper fields, redacted `Debug`, unchanged TOML round-trip, public field-type change under ADR-0011, and license/source policy for `zeroize`.
- Advisory/dependency policy: `cargo deny` for advisories, bans, licenses, and sources; `cargo tree -i russh`; confirm the resolved Eggress/`russh` versions and that no new ignore was added.
- Full default/no-default check, strict Clippy, full serial workspace suite, and full tooling suite as the final gates; record any failure, skip, or environment limitation truthfully.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test coordinator_c013 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib config -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test cli_contract -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_auth -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_sessions -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_identity -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test provider_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o009 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check advisories bans licenses sources
cargo tree --manifest-path rust/Cargo.toml -i russh
uv run pytest tests/tooling/test_workflow_hygiene.py tests/tooling/test_release_supply_chain.py -q --tb=short
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
~~~

For `security-hardening` M007, also run the disposable-host systemd qualification named by its plan and record the exact host commands/results. Do not invent a host result or claim a command that was not run.

## 12. Documentation updates

- `plans/closure/security-hardening/NNN-status.md` for each closed milestone; update the corresponding `plans/implementation/security-hardening/NNN-*.md` status in the same commit.
- `plans/subsystems/security-hardening-roadmap.md` — §12 milestone rows, current-milestone/status text, and decision-gate/blocker wording; keep `security-hardening` M006 and `security-hardening` M008 blocked and visible.
- `plans/registry.md` — active-roadmap row, closure entries in the recently-closed section, and blocked rows for `security-hardening` M006/M008, all consistent with the closure records.
- `architecture/` and operator docs named by the security plans only where executed verification shows a statement needs correction; no new security guarantee beyond the evidence.
- `plans/closure/public-production/010-status.md`, `plans/subsystems/public-production-roadmap.md`, and `plans/registry.md` on closure of this milestone, recording verified milestone dispositions and remaining blocked decisions.

## 13. Acceptance criteria

- Every one of `security-hardening` M001, `security-hardening` M002, `security-hardening` M003, `security-hardening` M004, `security-hardening` M005, `security-hardening` M007, and `security-hardening` M009 either has a closure record backed by executed checks covering its acceptance criteria, or has a documented open finding/corrective plan and remains open (or `conditionally closed` only with exact named missing evidence, risk, and future evidence).
- No milestone is closed on compilation or source inspection alone, with an unresolved `critical`/`high` finding, with an unrun required test treated as passed, or with an open corrective plan.
- `security-hardening` M006 remains blocked on an accepted signature-authority ADR and signing-key custody; checksum-only verification is not presented as equivalent. `security-hardening` M008 remains blocked on an Eggress release permitting `russh >=0.65`, an accepted vendoring ADR, or an accepted no-default-SSH ADR; no advisory exception is added, extended, or bypassed.
- Decision inputs for `security-hardening` M006 and `security-hardening` M008 are current, secret-free, and record the rejected shortcuts and operational prerequisites.
- The `security-hardening` roadmap, implementation plans, closure records, and `plans/registry.md` agree; the roadmap stays active while blocked milestones remain; no historical closure record is rewritten.
- Full default/no-default check, strict Clippy, serial workspace suite, tooling suite, release-doc validation where applicable, and dependency/advisory policy checks pass, with exact results recorded truthfully (including environment/host scope).

## 14. Stop conditions

Stop and report rather than improvise when:

- a required test or guard fails, or a security acceptance criterion is unmet; register a corrective plan or keep the milestone open instead of closing it;
- closing `security-hardening` M007 would require treating macOS unit-text or source inspection as a Linux systemd start, or no disposable host is available; record the exact missing host evidence rather than claiming closure;
- verifying `security-hardening` M006 would require choosing a signature mechanism, key custody/rotation, installer behavior, or provisioning keys without an accepted ADR; checksum-only is not an acceptable substitute;
- `security-hardening` M008 would require adding or extending an advisory ignore, updating Eggress without an accepted resolution, vendoring `russh`, or removing default SSH without an accepted ADR;
- a closure record would carry an unresolved `critical`/`high` finding, an open corrective plan, or a requirement row stating more than its cited evidence proves;
- an evidence collection path would expose a secret, credential, prompt, body, raw IP, or username, or a closure record would contain one;
- a change would require a runtime, schema, configuration, protocol, dependency, or installer change beyond the existing milestone scope, or would require modifying a historical closure record;
- `--no-default-features` parity, strict Clippy, or a planning/milestone guard cannot be kept green without weakening or suppressing it.

## 15. Closure evidence required

- Executed requirement-to-evidence matrices and exact commands/results for all seven implemented `security-hardening` milestones, with local/CI/disposable-host scope labelled and any failure/skip/not-run item explicit.
- Closure records for every milestone that passes, following the required template and naming the production implementation, verification, invariant/failure/compatibility/security reviews, documentation, unresolved findings, and roadmap disposition; exact closure baseline/commit references.
- For `security-hardening` M007: disposable-host systemd start evidence, unit comparison result, HTML header coverage (never on JSON), and `no-store` result; or, if unavailable, a conditionally closed record with exact missing host evidence, risk, and future qualification.
- For `security-hardening` M006 and `security-hardening` M008: current decision briefs with exact blockers, options, rejected shortcuts, and operational prerequisites; blocked rows remain in the roadmap and registry.
- Full default/no-default check, strict Clippy, serial workspace suite, tooling suite, release-doc validation where applicable, and `cargo deny`/`cargo tree -i russh` results.
- Final roadmap/registry/plan state consistent; `public-production` M010 closure record and roadmap/registry updates; confirmation that no secret leaked and no runtime/configuration/dependency change occurred outside an accepted decision.

## 16. Handoff notes

- Do not treat the active `security-hardening` implementation plans as closed. The verification must be executed and recorded; the plan header is not a closure record. Read each milestone's own §10–§15 before running.
- Do not begin by weakening or deleting a failing guard. If a test fails, record the exact failure and register a corrective plan/owning work; closure is the gate, not a reason to force a pass.
- `security-hardening` M006 and `security-hardening` M008 stay blocked. Do not write a signature mechanism or choose key custody here; do not change `deny.toml` or update Eggress here; no advisory exception or expiry extension is acceptable.
- `security-hardening` M007 needs a disposable Linux systemd host for its service-start evidence. A macOS unit-text check is not enough; if the host is unavailable, use the closure template's conditionally-closed path with exact missing evidence, risk, and future evidence, or leave it open.
- Use obvious test secrets only; never commit a real credential, token, prompt, body, raw IP, or username in a closure record or test output. Secret-free evidence is part of the acceptance.
- Run Rust tests serially (`--test-threads=1`); keep default/no-default parity, strict Clippy, the serial workspace suite, tooling guards, and dependency policy green. Record exact commands and local/host/CI context truthfully.
- When closing a milestone, update its closure record, implementation plan terminal status, roadmap §12 row/header, and registry entry atomically in the same commit; never rewrite a historical closure record. Keep the `security-hardening` roadmap active while blocked milestones remain.
- If a dependency resolves an advisory, run the locked release build, `cargo deny`, and the full serial suite as part of the accepted resolution; do not fold it into a closure-only edit.
