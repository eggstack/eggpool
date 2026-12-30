# Deployment and Packaging Milestone 014 — Packaged public-surface release qualification

Status: implemented

Repository baseline: `107735971e187fa00ab4cbba945c70277fe14cd4`

Source roadmap:

- `plans/subsystems/deployment-packaging-roadmap.md#7-milestones`
- `plans/subsystems/deployment-packaging-roadmap.md#12-milestone-status`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative`
- `plans/002-long-term-roadmap.md#phase-4--operations-integrations-and-deployment`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md` — the operator-public profiles and their fail-closed prerequisites are the product contract the smoke must observe; the fixture does not change that contract.
- Background only, not exercised: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`, `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md`, and `plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md` — no billing path is exercised by this smoke; no payment credential or external delivery endpoint is configured.
- None required. The milestone changes release qualification tooling only: no runtime, configuration, schema, route, public-figure, auth, or protocol behavior changes.

Primary class: infrastructure

## 1. Objective

Extend the built-artifact release qualification so every built wheel is installed and proves the packaged binary can start and serve the operator-public consumer surfaces in an isolated loopback environment, and make that public-surface check a required release-workflow gate alongside the existing local-profile smoke.

## 2. Why this milestone is ready

The public profile and public surface are already implemented and closed in the public-deployment roadmap, and the release qualifier and workflow validator already own the packaged-artifact smoke:

- The operator-public profiles (`public-invited`, `public-paid`), their fail-closed prerequisites, the public site, the member sign-in shell, discovery documents, and the embedded public assets are implemented production behavior. The public-deployment roadmap records those milestones closed.
- `scripts/qualify_release_wheel.py` is already invoked in each Linux/macOS release build job and currently checks wheel install, version/help, admin bootstrap, `check-config`, `/v1/healthz`, and `/static/dashboard.css` under `rust/config.sbc.example.toml` (a local-profile fixture).
- `scripts/validate_release_workflow.py` already requires a wheel qualification invocation for each target build job, and its tests reject workflow mutations.
- `docs/releasing.md` already states that a release cut must smoke-test the new API surfaces before publishing, but no automated check exercises an operator-public profile or a public route. The packaged artifact smoke currently proves only the local profile and embedded dashboard asset.
- No ADR is needed: the milestone adds a test fixture and release gate; it does not move the public compatibility contract or expose a new route.

## 3. Current implementation evidence

- `scripts/qualify_release_wheel.py::_check_config_and_health` copies `rust/config.sbc.example.toml`, replaces the port, runs `check-config`, bootstraps an administrator, starts `serve --verbose` with an isolated HOME/XDG tree, then waits for `/v1/healthz` and `/static/dashboard.css`. It never requests `/site`, `/site/docs`, `/site/models`, `/login`, `/site/register`, `/site/robots.txt`, `/site/sitemap.xml`, `/v1/readyz`, or a public-profile page, and it never asserts that the packaged binary preserves the profile gate.
- `rust/config.sbc.example.toml` leaves `[deployment]` unset, so the default local profile applies, and does not declare a member-intake arm, an email section, a declared public base URL, or the public capacity prerequisites.
- `rust/src/deployment.rs` defines `DeploymentProfile::{Local, PublicInvited, PublicPaid}` and validates their prerequisites; `docs/deployment.md` documents them. `public-invited` requires at least one enabled upstream account, one member-intake arm, `[registration].base_url`, and a usable `[email]` section while verification is in effect or invitations are enabled. An explicitly declared public capacity posture additionally requires a provider fan-in of at least 64 live connections, admission wait at most 10 seconds, and at least one declared admission rate.
- `rust/src/server/public_site.rs` owns the public page renderers and the code-owned public routes; `rust/src/server/member_surface.rs` owns the public sign-in/member shell. `rust/src/server/middleware.rs` profile-gates the public routes and front door.
- `rust/src/server/registration.rs` serves `/site/register` only under a public profile with registration enabled; its GET form is a bounded page with the public shell. The qualification must not depend on a live SMTP send or provider call.
- `scripts/qualify_release_wheel.py` currently defaults `--version` to `0.8.0`, a stale literal, while the release workflow always passes the derived version. This milestone should remove the stale default or require the argument explicitly.
- The existing release workflow contract is tested by `tests/tooling/test_release_supply_chain.py`, `tests/tooling/test_release_workflow_versions.py`, and `tests/tooling/test_release_packaging.py`. No focused test currently asserts a public-profile packaged smoke or its requirement in every target build job.

## 4. Invariants that must not regress

- **No runtime change.** No Rust source, configuration schema, route, middleware, public renderer, migration, asset, or response contract changes. The fixture is test-only and must not become a default; `local` stays the default profile.
- **Loopback and offline.** The smoke performs no external network call, no provider request, no SMTP connection, no billing delivery, and no DNS dependency. All endpoints and config origins use loopback addresses. No real credentials or third-party keys are used; a synthetic environment value for the fixture is generated in the qualifier and never printed.
- **No secret disclosure.** Output is bounded JSON naming checks and results only; it never includes config content, environment values, tokens, passwords, cookies, or HTML bodies. Any failure detail is secret-free and short.
- **Existing smoke preserved.** The existing package-manager install/uninstall, version/help, local-profile startup, dashboard asset, and runtime independence checks continue to run on every target. The public check adds coverage; it does not replace or weaken the local one.
- **Profile gate proven both ways.** The public smoke proves the public profile mounts and serves the public surfaces, and the local smoke proves the local profile does not expose `/site` anonymously. A packaged build that mounts public routes under local or omits them under public fails.
- **Release workflow gate.** Every built target wheel invocation includes the public-surface check; a workflow that drops it fails `scripts/validate_release_workflow.py` and ordinary CI. The check uses the derived release version, never a literal.
- **Deterministic cleanup.** Every started server is terminated and waited/killed in `finally`; temporary roots are disposable; bounded deadlines and observable status polling replace fixed sleeps.
- **No capacity claim.** Starting a public profile with declared capacity prerequisites proves configuration acceptance and packaging only. It does not measure throughput, latency, open-stream capacity, or a serving envelope; public-production M038 and public-deployment M008 stay separate.
- **No signature claim.** Release qualification is functional evidence only; security hardening M006 remains separate.

## 5. Scope

### In scope

- Extend `scripts/qualify_release_wheel.py` with a public-profile packaged smoke that runs on each target wheel after the existing local smoke.
- Generate the smoke config inside the disposable temp root from a minimal, explicit public-profile fixture (not a shipped default config): `public-invited`, one enabled loopback-compatible/local provider account, `[registration].enabled = true`, a declared loopback `base_url`, a loopback `[email]` configuration that requires no send, and explicit public capacity prerequisites if declaring `capacity = "public"`; otherwise keep capacity inherited and assert the profile is still resolved. Prefer the smallest fixture that exercises the public profile and its prerequisites without pretending to be a deployable production config.
- Bootstrap the synthetic administrator using the existing CLI path, start the server with `serve --verbose`, and assert bounded HTTP responses and markers for `/v1/healthz`, `/v1/readyz`, `/site`, `/site/docs`, `/site/docs/quickstart`, `/site/models`, `/site/pricing`, `/site/robots.txt`, `/site/sitemap.xml`, `/site/register`, and `/login` (the exact public path set is read from the current route definitions during implementation; do not invent routes). Also assert `/site` is refused or not anonymously served under the existing local fixture.
- Assert public HTML carries the public CSP marker/header and the public navigation shell rather than an unthemed error page; do not pin incidental copy that future public-surface polish can change without a contract reason.
- Require an explicit `--public-surface-smoke` flag (or equivalent clearly named option) in every target build job's qualifying invocation and make the flag run the new check; reject an invocation that omits it in `scripts/validate_release_workflow.py`.
- Remove the stale `--version` default `0.8.0` or require the release version explicitly, so the qualifier cannot test a stale literal.
- Add focused tooling tests for the generated fixture contract, public path checks, negative local-profile gate, failure cleanup, and workflow-validator rejection of a dropped public smoke.

### Explicitly out of scope

- Changing public routes, renderers, stylesheets, assets, session/CSRF semantics, registration thresholds, rate limits, or capacity prerequisites.
- Live SMTP verification, invitation email delivery, payment checkout/credit/top-up, provider inference, model directory publication, or benchmark/statistics data seeding.
- Measuring concurrency, latency, throughput, or open-stream capacity (public-production M038 / public-deployment M008).
- Adding a new CLI flag to the binary, a test-only runtime mode, a new configuration key, or a new example config file shipped as a default.
- Modifying existing release manifests, artifact names, supported targets, package-manager channels, or publication authority.
- Replacing the local-profile smoke or the package-manager wheel tests.

## 6. Required production changes

### Qualifier

Extend `scripts/qualify_release_wheel.py` only. Factor a pure helper that builds the public-profile fixture text from the expected version and loopback port, so tests can validate the fixture without starting a binary. The fixture must:

- set `[deployment].profile = "public-invited"`;
- configure one enabled provider account that is valid at `check-config` without a real credential (prefer a keyless local provider profile or a synthetic environment reference set only in the qualifier and never printed); do not require an external call;
- enable registration and set a declared loopback `base_url`;
- provide a valid `[email]` section using loopback and `tls = "none"` semantics where the current validator allows it, without connecting or sending;
- declare a loopback listener port and isolated HOME/XDG paths inside the disposable root;
- leave `deployment.capacity` at `inherit` unless the smoke explicitly sets the prerequisites; if it declares `capacity = "public"`, set the provider fan-in, admission wait, and admission rate values the current validator requires. The acceptance evidence must state which posture the smoke exercises and not claim capacity.

Start the public-profile server with `serve --verbose`, poll `/v1/healthz` and `/v1/readyz` with bounded deadlines, then GET the public pages. For each expected page assert: status 200, response is HTML/text as appropriate, body contains a stable public-shell marker (for example the `site-shell`/nav marker already used by public tests) and not an internal error marker, and the public HTML CSP header is present. For `/site/robots.txt` and `/site/sitemap.xml`, assert status 200, expected content type, and the declared loopback origin/sitemap marker. For `/login`, assert the public sign-in shell renders; do not attempt a browser/session flow. For `/site/register`, assert the registration GET form is present with its CSRF field semantics, not a 422/403 refusal. Confirm no `Set-Cookie` containing a real secret or sensitive config value is logged.

Keep the existing local profile check and add a negative assertion that anonymous `/site` is not served as the public site under the local profile (assert the observed local refusal/status contract rather than guessing a route). The existing admin bootstrap and health checks stay unchanged.

Restructure server start into one helper that accepts a config path and assertion callable, uses a bounded readiness loop, and always terminates/reaps the child in `finally`. Do not synchronize with fixed sleeps; wait on the observable HTTP response or process exit. Ensure exceptions report which check failed without dumping HTML or environment.

Make the version parameter required or derive it from the wheel metadata; remove the `0.8.0` fallback. Update the release workflow invocations to pass the derived version and the explicit public-smoke flag.

### Workflow validator and tests

Extend `scripts/validate_release_workflow.py` so each `build-wheel-*` job must call `qualify_release_wheel.py` with the derived version argument and the public-smoke option. Keep existing requirements for the target class, Maturin pin, build-once artifact production, and read-only permissions. Add negative tests for: missing public flag, stale literal version, missing version gate, local-only qualifier invocation, and a target build that never runs the qualifier.

Update `tests/tooling/test_release_supply_chain.py`, `tests/tooling/test_release_workflow_versions.py`, and add focused qualifier tests as needed in a new file if the existing packaging test file is not the right owner. Tests should exercise pure fixture generation and assertion helpers with fake responses/process fixtures so the ordinary tooling suite does not require a built wheel or network. The release workflow build jobs remain the live proof on the supported targets; a closure record must say whether a built wheel smoke was exercised.

### Documentation

Update `docs/releasing.md` to state the public-profile packaged smoke is required before publishing and to describe what the qualifier does and does not prove (public profile startup and rendered public surfaces; not live email, billing, provider inference, or capacity). Update any release-doc guard phrases required by `scripts/validate_release_docs.py` without altering the binary-first authority. Do not rewrite historical release notes or existing closure records.

## 7. Ordered work packages

### Work package A — Build the public-profile fixture and smoke helper

Intent: make the packaged binary prove the consumer-facing profile starts and serves the public surface without external services.

Required changes: add the fixture builder, public server start/stop helper, public page assertions, local negative gate assertion, and stale-version-default removal in `scripts/qualify_release_wheel.py`. Keep the existing local smoke intact.

Acceptance evidence: a local focused test validates the generated fixture's required sections and loopback-only addresses; a deliberate missing prerequisite or wrong profile fails the fixture check; server cleanup runs on every path.

### Work package B — Require the smoke in the release workflow contract

Intent: ensure no target can be published from a build that skipped the packaged public-surface check.

Required changes: add the explicit flag to every build-wheel job invocation and extend `scripts/validate_release_workflow.py` and its tests.

Acceptance evidence: validator passes on the updated workflow; mutated workflows missing the flag, missing the version, or calling only the local smoke fail with bounded secret-free errors.

### Work package C — Update release documentation and verify

Intent: make the release procedure and packaged evidence match the shipped product surface.

Required changes: update `docs/releasing.md`, run the full tooling/doc checks, and record whether a real built-wheel smoke ran in the closure evidence.

Acceptance evidence: docs validator, ruff, pyright, focused tests, full tooling suite, and `git diff --check` pass; no runtime Rust/schema/config/migration files changed.

## 8. Failure, cancellation, restart, contention semantics

- A server that fails to start, returns a non-200 public page, omits the public shell/CSP, or serves `/site` under local fails the qualifier after bounded polling. The child server is always terminated in `finally`; a cleanup failure is reported and fails the run rather than leaving a listening process.
- Each target runs in its own disposable root and port, so release matrix jobs do not share state or fixed ports. Concurrent local runs use OS-assigned free ports and temporary directories; no fixed port is assumed.
- No server state is persisted between checks except the disposable root used by the same qualifier; the public fixture uses its own database and must not touch operator data or the repository checkout.
- Cancellation/termination of the qualifier follows the existing subprocess cleanup pattern and reaps the server process. If a poll times out, report the bounded phase and observed status, never a secret or raw response body.
- A skipped live check is not equivalent to a pass. The release workflow always requires the flag and the build job fails if the built wheel or server cannot complete the smoke; developer hosts may only skip the live portion in focused unit tests when explicitly reported.

## 9. Compatibility and migration

No runtime compatibility, schema, migration, or configuration change. The smoke fixture lives only in temporary test roots and is never read by the server unless the qualifier starts it explicitly. Existing local-profile qualification and all package-manager install paths remain valid. Older source tags continue to use their own historical qualifier; no immutable artifact or closure record is rewritten.

## 10. Required tests

- Focused Python tests for the public fixture builder: required public profile fields, loopback-only addresses, no real secrets, no production base URL, and no declaration of a capacity posture unless its prerequisites are present.
- Focused tests for public page assertions using a fake HTTP responder or local fixture server: pass on expected shell/CSP markers, fail on error page/missing CSP/absent route; verify the local-profile negative gate.
- Cleanup/timeout tests with a child process fixture that ignores or answers health requests, ensuring the helper kills/reaps and returns a bounded error without fixed-sleep synchronization.
- `scripts/validate_release_workflow.py` positive and negative mutation tests; update `tests/tooling/test_release_supply_chain.py` and `tests/tooling/test_release_workflow_versions.py` expectations that count or inspect target build invocations.
- No Rust test changes expected; if any Rust file changes, run the focused and full serial suites per the development skill.

## 11. Required verification commands

```bash
cd /Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261227-6c81a78f
uv run python scripts/validate_release_workflow.py .github/workflows/release.yml .github/workflows/qualification-release-artifacts.yml .github/workflows/qualification-public-release.yml
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/test_release_packaging.py tests/tooling/test_release_supply_chain.py tests/tooling/test_release_workflow_versions.py -q --tb=short
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
/usr/bin/git diff --check
```

Where a built wheel for the host target is available, run `scripts/qualify_release_wheel.py <wheel> --target-class <target> --version <version> --public-surface-smoke` in an isolated temp root and record the result; otherwise the hosted workflow build jobs are the live evidence and must be named as not locally run.

## 12. Documentation updates

- `docs/releasing.md`: state the required packaged public-profile smoke, its loopback/offline scope, and what it does not prove.
- Any other release-doc guard text only if `scripts/validate_release_docs.py` requires it; do not change supported targets, binary-first authority, or current published release wording.
- `plans/subsystems/deployment-packaging-roadmap.md` and `plans/registry.md`: add M014 to the roadmap milestone body/status table and dependency-ready list.

## 13. Acceptance criteria

- Every built wheel on each supported target qualifies through the existing package-manager install path and then starts a synthetic `public-invited` profile with isolated loopback config/data, answering `/v1/healthz`, `/v1/readyz`, the public site/documentation/model/pricing routes, discovery files, registration form, and public sign-in page with expected status and public-shell/CSP markers.
- The packaged local-profile check still passes and proves anonymous `/site` is not served as the public site.
- The qualifier never contacts an external network, SMTP server, provider, billing endpoint, or payment service; it never prints a credential or config value; it cleans up every child process and temp root.
- The release workflow validator requires the public smoke in every wheel target build and rejects mutation; ordinary CI runs the validator.
- No Rust runtime, schema, migration, public renderer, route, config key, or supported target changes; `validate_release_docs.py`, lint/type checks, focused tests, full tooling tests, and `git diff --check` pass.
- Closure evidence states whether a real built-wheel run was executed and does not claim capacity or signature coverage.

## 14. Stop conditions

Stop and report rather than improvise if:

- starting `public-invited` requires an external SMTP connection, a real provider credential, an operator-provided public origin, or a new runtime flag/config key that does not exist;
- the public profile cannot start in an isolated loopback test configuration without changing production validation or defaults;
- any public route requires seeding operator data or a browser flow to return a basic 200 shell, or the stable marker would force pinning incidental copy unrelated to the contract;
- the smoke would need to call a live provider, SMTP server, billing service, or payment endpoint to pass;
- a runtime/public-surface change becomes necessary; that belongs in the public-deployment subsystem, not this packaging milestone;
- adding the guard requires changing release manifest schema, target matrix, or immutable historical artifacts.

## 15. Closure evidence required

- Exact changed paths and no-change statement for Rust runtime/schema/config/public renderers.
- Fixture scope (profile, route list, headers/status assertions, whether `capacity` was inherited or explicitly declared with prerequisites).
- Focused qualifier test results and workflow-validator positive/negative test results in §11.
- Docs validator, full tooling suite, ruff, pyright, and `git diff --check` results.
- Whether a real built-wheel public smoke ran locally or only in a hosted build; name any skipped live proof explicitly. Do not claim a release was published.
- Confirmation that no live SMTP, provider, billing, payment, or network call is required or made.

## 16. Handoff notes

- The smoke fixture must be generated in the temporary test root only; do not add a default public config to the repository or change `rust/config.sbc.example.toml` to public.
- The foreground server path is `serve --verbose`; reuse the existing qualifier start/stop pattern and existing admin bootstrap.
- Keep all assertions on stable architectural markers (public shell, route availability, CSP header) rather than frozen prose or visual styling.
- `public-production M038` and `public-deployment M008` remain the owners of capacity/open-stream evidence; do not derive any capacity claim from this functional smoke. `security-hardening M006` remains the owner of signing.
- M015 consumes this qualifier's flag in the 0.9.0 release candidate; do not add a second qualifier path in the release workflow.
