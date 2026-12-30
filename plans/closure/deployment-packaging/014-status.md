# Deployment and Packaging Milestone M014 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-packaging/014-packaged-public-surface-release-qualification.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-packaging-roadmap.md#12-milestone-status`

Repository baseline reviewed: `107735971e187fa00ab4cbba945c70277fe14cd4`.

Implementation commits or pull requests:

- Uncommitted working tree on baseline `107735971e187fa00ab4cbba945c70277fe14cd4` — packaged public-surface wheel qualification, required workflow gate, validator rules, tests, documentation, and bounded runtime-directory fix. No release tag, publication, or hosted workflow run was performed.

## 1. Executive finding

The packaged public-surface qualification is implemented and was exercised locally against a real built `0.9.0` macOS arm64 candidate wheel. The qualifier installs the wheel through the package-manager paths, preserves the local-profile smoke and its negative `/site` gate, starts a generated loopback-only `public-invited` fixture, and asserts the public site, documentation, model and pricing pages, discovery files, registration form, public sign-in page, health/readiness responses, public shell, and public CSP markers without external network, SMTP, provider, billing, or payment calls. Every wheel build job now requires an explicit derived `--version` and `--public-surface-smoke`, and the release workflow validator rejects workflows that drop either. The milestone is closed; the local live run passed through pip, uv, and native runtime paths, with only the pipx host path skipped as recorded in section 10.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Generated public-profile fixture is test-only, loopback-only, and minimal; local remains the default profile | `scripts/qualify_release_wheel.py`; `tests/tooling/test_release_public_surface.py` (69 passed) | pass | Fixture uses `public-invited`, loopback server and origin, isolated database, loopback email with verification and invitations disabled, disabled model refresh and a loopback provider; it omits `deployment.capacity`, inheriting the ordinary posture rather than declaring capacity. |
| Public smoke proves health, readiness, public HTML pages, registration form, sign-in page, robots, and sitemap with expected statuses, public shell, and public CSP markers | `scripts/qualify_release_wheel.py`; local built-wheel qualification in §4; focused tests | pass | Assertions cover `/v1/healthz`, `/v1/readyz`, `/site`, `/site/docs`, `/site/docs/quickstart`, `/site/models`, `/site/pricing`, `/site/register`, `/login`, `/site/robots.txt`, and `/site/sitemap.xml`; local built-wheel run reported `public_surface_smoke: pass`. |
| Existing local-profile smoke is preserved and proves anonymous `/site` is not served as the public site | `scripts/qualify_release_wheel.py`; focused tests; local built-wheel run | pass | The local fixture still checks health and the existing dashboard asset and adds the local-profile negative gate (`401`, `403`, or `404` and no public shell). The real built-wheel run passed. |
| Every wheel target build job passes the explicit derived version and requires `--public-surface-smoke`; validator rejects omissions and stale literals | `.github/workflows/release.yml`; `scripts/validate_release_workflow.py`; workflow validator in §4; focused tests | pass | `--version` is required with no default; every wheel build invokes the public smoke; validator mutation tests reject missing flag, missing version, local-only qualification, and missing target qualification. |
| Deterministic startup/cleanup uses bounded polling and reaps child processes and temporary roots | `scripts/qualify_release_wheel.py`; regression test `test_run_server_check_uses_bounded_private_runtime_directory`; focused tests | pass | `_wait_until_ready` polls health with a bounded deadline; `_run_server_check` terminates, waits, then kills and reaps in `finally`; `_short_runtime_directory` creates a private short runtime path with a 103-byte socket-path bound and cleans it in an outer `finally`. |
| Real built-wheel public smoke is executed locally where a host-target wheel is available | Manual candidate wheel build; qualifier run in §4 | pass | The locally built macOS arm64 `0.9.0` wheel qualified through pip, uv, and native runtime paths; pipx was explicitly skipped with its host reason in §10. This was a local candidate build, not an official published release artifact. |
| No Rust runtime, schema, migration, public renderer, route, config key, or supported-target change | Repository change inspection; full focused and tooling suites in §4 | pass | M014 changes release qualification tooling, workflow contract, tests, and documentation only. The generated fixture lives only in disposable temporary roots; no shipped default configuration changed. |
| Documentation, validators, lint, type-check, full tooling suite, and whitespace check pass | §4 | pass | Release-docs validator passes; full tooling suite passes with one host-dependent skip; Ruff, Pyright, and `git diff --check` pass. |

## 3. Production implementation evidence

- `scripts/qualify_release_wheel.py` remains the single packaged-wheel qualifier. It adds `build_public_profile_fixture` and `validate_public_profile_fixture` for the generated loopback-only `public-invited` configuration, pure assertion helpers for health, public HTML/CSP/shell, registration, sign-in, robots, sitemap, and the local negative gate, and `assert_public_surface` to exercise the complete public path set. The qualifier requires `--version` explicitly, adds `--public-surface-smoke`, runs the public check after the existing local smoke, emits bounded secret-free JSON, and reports a skipped result only when a host package-manager path is explicitly unavailable.
- `_short_runtime_directory` creates a private short runtime directory under a bounded base, verifies the Unix socket path length against the platform limit, and removes the directory in an outer `finally`; `_run_server_check` overrides `XDG_RUNTIME_DIR` for each server check and always terminates, waits for, and reaps the child in `finally`. `_wait_until_ready` uses bounded observable HTTP polling rather than fixed sleeps.
- `.github/workflows/release.yml` passes the derived release version and `--public-surface-smoke` in every release wheel build job; the workflow validator was extended to require both and reject target builds that omit either, invoke only the local smoke, or hardcode a version.
- `scripts/validate_release_workflow.py` enforces the required public smoke and version derivation alongside the existing Maturin pin, target matrix, build-once, and least-privilege rules; `tests/tooling/test_release_public_surface.py` covers fixture contracts, assertion helpers, cleanup, negative local gate, and workflow mutations; `tests/tooling/test_release_supply_chain.py` and `tests/tooling/test_release_workflow_versions.py` expectations remain satisfied.
- `docs/releasing.md` states the required packaged public-profile smoke, its loopback/offline fixture scope, what it proves, and what it does not prove (live SMTP or invitation delivery, provider inference, seeded model data, billing/payment, browser flows, capacity/open-stream behavior, and signing).
- No Rust source, schema, migration, configuration key, public renderer, route, middleware, public-page copy, or supported target changed.

Planning records updated: `plans/subsystems/deployment-packaging-roadmap.md` milestone body and section 12 row 14; `plans/registry.md` recently-closed table and subsystem summary; `plans/implementation/deployment-packaging/014-packaged-public-surface-release-qualification.md` status `implemented`; this closure record.

## 4. Verification executed

### Commands run

```bash
cd packaging/pypi && MACOSX_DEPLOYMENT_TARGET=11.0 uv run --no-project --with maturin==1.14.1 maturin build --locked --release --target aarch64-apple-darwin --compatibility pypi --strip false --out ../../dist/release/macos-arm64
/Library/Frameworks/Python.framework/Versions/3.14/bin/python3 scripts/qualify_release_wheel.py dist/release/macos-arm64/eggpool-0.9.0-py3-none-macosx_11_0_arm64.whl --target-class macos-arm64 --version 0.9.0 --public-surface-smoke
uv run python scripts/validate_release_workflow.py .github/workflows/release.yml .github/workflows/qualification-release-artifacts.yml .github/workflows/qualification-public-release.yml
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/test_release_public_surface.py -q --tb=short
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
/usr/bin/git diff --check
```

### Results

- Manual candidate wheel build: exit 0; produced `eggpool-0.9.0-py3-none-macosx_11_0_arm64.whl` (26,030,081 bytes) in the ignored local release output directory. The build used pinned Maturin 1.14.1 directly because the release artifact builder requires a clean checkout; this is local candidate evidence, not an official published artifact.
- Live built-wheel qualifier: exit 0 with result `{"native_runtime":{"python_path":"unavailable","status":"pass"},"pip":{"public_surface":"pass","status":"pass","uninstall":"pass","version_command":"pass"},"pipx":{"reason":"pipx host cannot install target wheel","status":"skipped"},"public_surface_smoke":"pass","target_class":"macos-arm64","uv":{"status":"pass","uninstall":"pass","version_command":"pass"},"version":"0.9.0","wheel":"eggpool-0.9.0-py3-none-macosx_11_0_arm64.whl"}`. The pip, uv, and native-path checks passed, the public surface smoke passed, and pipx was explicitly skipped.
- An initial live built-wheel run failed with `wheel-installed server exited before readiness (code 1)` because the second server check reused a long macOS temporary runtime path for the local control Unix socket. The bounded private `_short_runtime_directory` fix and its regression test resolved the failure; the rerun passed as recorded above. No unfixed failure remains.
- Release workflow validator: `pass` for the release contract with 65 actions and 16 jobs, including the three container jobs; both qualification workflows pass. Release documentation validator: `pass`, `docs_checked: 7`, `version: 0.9.0`.
- Focused public-surface tests: 69 passed. Full tooling suite: 1008 passed, 1 skipped; the skip is the artifact-level inspection in `test_release_packaging.py` (`run the release packaging build before artifact-level inspection`), which needs prebuilt release artifact output and is unrelated to the public-surface smoke. The focused public-surface suite had no skips.
- Ruff format check: exit 0, 131 files already formatted. Ruff check: `All checks passed!`. Pyright: `0 errors, 0 warnings, 0 informations`. `/usr/bin/git diff --check`: exit 0.
- No hosted workflow was run, no tag or release was created, and no artifact was published. No live SMTP, provider inference, billing, payment, or external network call was required or made by the qualifier.

## 5. Invariant review

- **No runtime change.** M014 changes qualification tooling, workflow validation, tests, and documentation only; local remains the default profile, and the generated fixture exists only in disposable temporary roots.
- **Loopback and offline.** The fixture binds server and origin to `127.0.0.1`, uses loopback provider and email endpoints with model refresh disabled and no send, and performs no external network, SMTP, provider, billing, payment, or DNS call. A synthetic bootstrap password and synthetic environment value stay in the qualifier's process boundary and are not printed.
- **No secret disclosure.** Output is bounded JSON of named checks and results only; it does not include configuration content, environment values, tokens, passwords, cookies, or HTML bodies. Failure details are short and secret-free.
- **Existing smoke preserved.** The original local-profile package-manager install/uninstall, version/help, health, and dashboard checks remain; the public check adds coverage without weakening them.
- **Profile gate proven both ways.** The public fixture proves the public profile serves the public surfaces and headers; the local fixture proves anonymous `/site` is refused and lacks the public shell. The real built-wheel local run passed both sides.
- **Release workflow gate.** Every release wheel build invocation carries the explicit derived version and `--public-surface-smoke`; validator mutation tests reject missing flag, missing version, local-only smoke, stale literal, and missing target qualification.
- **Deterministic cleanup.** Every started server is terminated, waited, killed if needed, and reaped in `finally`; temporary roots and the bounded runtime directory are removed; readiness and shutdown use bounded polling rather than fixed sleeps.
- **No capacity or signature claim.** Starting the public profile proves packaging and configuration acceptance only; `public-production M038` and `public-deployment M008` retain capacity/open-stream ownership, and `security-hardening M006` retains signing ownership.

## 6. Failure and recovery review

The initial live built-wheel public smoke failed because the long macOS temporary path caused the local control Unix socket path to exceed the platform limit after the first local server check. The fix creates a short private runtime directory per server check, verifies the socket-path bound before starting the server, overrides `XDG_RUNTIME_DIR` for that child only, and removes the directory in an outer `finally`; a focused regression test covers sequential checks, socket-length bounds, success cleanup, and failure cleanup. The real built-wheel rerun passed. The qualifier always terminates and reaps a child in `finally` and reports a bounded phase on timeout without exposing a secret or raw HTML. The local profile's negative `/site` gate and the public fixture's missing-prerequisite checks fail closed in tests. No hosted Linux target or pipx install was executed locally; both are explicitly recorded in section 10 rather than counted as local passes.

## 7. Migration and compatibility review

No schema, migration, configuration key, route, renderer, or public response contract changed. The fixture is generated only inside a temporary root and is never a shipped default; `rust/config.sbc.example.toml` remains a local-profile example. The local-profile qualification remains valid and the public smoke is additive. Older source tags continue to use their historical qualifier, and no immutable artifact, release manifest, or historical closure record was changed. No release manifest schema or target matrix changed. The workflow gate applies to future target builds and derives the version from the release authority.

## 8. Security review

The public smoke uses only loopback addresses and synthetic fixture values, with no real credential, provider key, SMTP delivery, payment endpoint, or external network dependency. It asserts the public CSP markers, public shell, registration form action and CSRF field/cookie attributes, and sign-in form while avoiding assertions on incidental copy. The local gate proves public routes are not exposed under the local profile. Output is bounded secret-free JSON; no configuration content, environment values, passwords, cookies, or HTML bodies are printed. Child processes are deterministically terminated and reaped, and temporary roots are bounded. The fixture does not declare explicit capacity prerequisites, so it makes no capacity or serving-envelope claim; `security-hardening M006` remains separate and no signature claim is made.

## 9. Documentation and operations

`docs/releasing.md` documents the required packaged public-profile smoke, the loopback/offline fixture scope, the required derived version and flag in every wheel target build, the validator gate, the bounded cleanup behavior, and the exact non-claims (no live SMTP or invitation delivery, provider inference, seeded model data, billing/payment, browser flows, capacity/open-stream proof, or signing). `scripts/validate_release_docs.py` passes with the updated candidate version wording. No runtime command, configuration leaf, diagnostic, or operator workflow changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The local macOS arm64 live qualification skipped the pipx host path (`pipx host cannot install target wheel`) | pip and uv package-manager paths and the native-runtime path passed, but pipx installation of this target wheel was not observed locally. | Exercise the wheel through pipx on a compatible host or via the normal hosted release workflow; this is not a functional failure of the qualifier or wheel. |
| low | Hosted Linux wheel target build/qualification jobs were not run during candidate staging | Live Linux architecture and packaged public-surface evidence for those targets remains with the normal release workflow; the local live built-wheel smoke passed on macOS arm64. | The first hosted release workflow run supplies Linux evidence as normal release verification; no M014 capability gap remains open. |

## 11. Roadmap disposition

Milestone closed. The packaged public-surface qualification is implemented, required by every wheel target build job, covered by focused and workflow-mutation tests, documented, and locally exercised on a real built candidate wheel through pip, uv, and native paths with the public surface passing and the local negative gate passing. The two recorded low findings are evidence-scope notes, not blockers. Deployment and Packaging M015 was able to proceed and is closed; Deployment and Packaging M013 remains conditionally closed on its own hosted container-build evidence, and M010/M011 remain independent.

## 12. Registry updates

`plans/registry.md` moves M014 from the dependency-ready table to recently closed and updates the Deployment and Packaging subsystem summary. `plans/subsystems/deployment-packaging-roadmap.md` records M014 as closed in section 12 with this closure record. The implementation plan status is `implemented`. These updates are applied in the same uncommitted working-tree change set.
