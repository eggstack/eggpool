# Public Deployment Milestone 025 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/public-deployment/025-metering-a-member-on-an-operator-public-instance.md

Source subsystem roadmap:

- plans/subsystems/public-deployment-roadmap.md#milestone-25--metering-a-member-on-an-operator-public-instance

Repository baseline reviewed: 4d7c41dc on branch feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378` — the M025 operator-public member rate default, the console readiness projection, and the secret-free startup notice.

## 1. Executive finding

The M025 implementation is complete. The full workspace and tooling verification matrix passed, including formatting, strict Clippy with and without default features, no-default-feature checking, the full serial workspace suite, Python tooling, and release-doc validation (details in section 4). A public non-administrator whose selected plan or prepaid rate tier is wholly empty receives the code-owned defaults of 2 concurrent requests, 30 requests per minute, and 20,000 tokens per second. The default is resolved in the admission snapshot before body reading and carried through the existing request/publication path; ADR-0016 funding-source selection is unchanged. Explicit partial tiers, administrators, and local instances are not changed.

The real-socket test admits 30 member requests and rejects the next with HTTP 429, the fixed `short_window_rate_limited` detail, principal scope, and a positive `Retry-After`. The observed header value was `Retry-After: 2`, the refill-derived value the unchanged 30-per-minute token bucket produces. The source plan requires the refusal to keep a valid, positive recovery header; it states no particular number, so the existing refill-derived value satisfies the requirement. No limiter-semantics change was made and none was needed.

A live CLI startup under the `public-invited` profile was captured from the rebuilt `rust/target/debug/eggpool`. The startup notice reported the code-owned defaults of 2 concurrent requests, 30 requests per minute, and 20,000 tokens per second; the captured log and invocation details are recorded in section 4.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Code-owned defaults are exactly 2 concurrent, 30 requests/minute, and 20,000 tokens/second | `rust/src/model_policy.rs:43-64`; `rust/tests/on_prem_model_policy.rs` (resolver matrix and constant-pinning test) | pass | The resolver matrix asserts the literal ceilings 2 / 30 / 20,000 rather than the production constant, so a change to the constant fails the test instead of redefining the expectation; a second test pins the exported constant to the same literals. The matrix covers invited/paid members, empty/partial/full tiers, public admin, and local member; the full serial workspace suite passed.
| Apply only to non-admins on operator-public profiles, and only when the selected source tier is wholly empty | `rust/src/model_policy.rs:54-64,182-198`; `rust/src/server/middleware.rs:638-648,673-689` | pass | Both source-specific tiers are resolved on one immutable policy snapshot. The existing source selector and downstream publication path are unchanged. |
| Explicit partial/full tier remains unchanged | `rust/tests/on_prem_model_policy.rs:739-782` | pass | The partial case sets only concurrency and expects the exact same tier, leaving the other dimensions unset. |
| Real request path enforces the public member request-rate ceiling | `rust/tests/server_transport.rs:369-435` | pass | 30 requests are admitted; the following request returns 429 before body reading, with the fixed detail and principal scope. `Retry-After` is valid and positive; the observed value is the existing limiter's refill-derived 2 seconds, which the plan's "keep a recovery header" requirement accepts. |
| Public administrator remains outside the default | `rust/tests/server_transport.rs:429-435` | pass | 31 administrator requests do not receive 429. Resolver matrix independently covers `admin`. |
| Local member behavior is unchanged | `rust/tests/server_transport.rs:469-485`; resolver matrix above | pass | 31 local member requests do not receive 429. |
| No stored tier or budget rule is created or modified | `rust/tests/server_transport.rs:375-398,438-461` | pass | Member plan/prepaid tiers and member/instance budget rules are empty before and after the public requests. |
| Operator console shows the public-only default, values, readiness, and absence of a spend cap | `rust/src/server/dashboard/admin.rs:669-684`; `rust/src/server/dashboard/render/admin.rs:656-676`; test at `rust/src/server/dashboard/render/admin.rs:974` | pass | Renderer test checks public values/readiness/spend-cap text and that local markup omits the default. Readiness is informational, not a startup gate. |
| Secret-free startup line is present for operator-public profiles | `rust/src/server/mod.rs:1306-1313`; `/tmp/eggpool-m026-mobile.LDz7Jk/live-server.log` | pass | Captured live during startup of the rebuilt worktree binary under `public-invited` at `127.0.0.1:11887`. The second log line is `operator-public member rate default applies` with `max_concurrent=2`, `max_requests_per_minute=30`, and `max_tokens_per_second=20000`; the two-line log contains no member name, identity, token, prompt, upstream URL, or key. |
| No migration, configuration leaf, spend cap, durable window/state, or automatic profile/budget provisioning | M025 implementation diff; request-path state assertions above | pass | Changes are code-owned resolution, console/readiness, startup diagnostic, and tests only. |
| Documentation deltas are applied | Section 9a below; `docs/deployment.md` (`### Operator-public member default rate tier`); `architecture/deep-dive-on-prem-user-access.md` (`### Funding-source rate ceilings`); `CHANGELOG.md` (`### Changed`) | pass | The verbatim text in section 9a is applied in the same change set. |
| Full workspace and tooling verification matrix | Section 4 | pass | Full serial workspace suite: 1661 passed, 0 failed, 2 ignored; tooling suite: 384 passed, 1 skipped. Every command recorded in section 4 exited 0. |

## 3. Production implementation evidence

- `rust/src/model_policy.rs:43-64` owns the one default constant and pure whole-tier resolver. `rust/src/model_policy.rs:182-198` clones the snapshot and independently resolves its plan and prepaid tiers without changing the stored snapshot.
- `rust/src/server/middleware.rs:638-648` resolves the policy and deployment default before request-body reading. The per-principal RPM limiter at `rust/src/server/middleware.rs:673-689` reads the selected source-specific tier from that same snapshot. Existing token/concurrency consumers receive that admission snapshot; neither `coordinator/endpoints.rs` nor `coordinator/publication.rs` was changed.
- `rust/src/server/dashboard/admin.rs:669-684` supplies deployment profile and instance-budget rules to the profile renderer. `rust/src/server/dashboard/render/admin.rs:600-625` adds conditional public-only text and readiness; the test is at `rust/src/server/dashboard/render/admin.rs:919-934`.
- `rust/src/server/mod.rs:1291-1298` emits the numeric, secret-free startup event only for an operator-public profile.
- `rust/tests/on_prem_model_policy.rs:739-782` contains the resolver matrix. `rust/tests/server_transport.rs:369-485` covers the 30-request real-socket limit, admin and local controls, persisted empty tiers, and unchanged budget rules.
- The transport fixture synchronizes its test-only account row and uses a dummy inline credential; no environment key or production credential is required.

## 4. Verification executed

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

### Live startup capture

Invocation: `rust/target/debug/eggpool serve --verbose`, with `EGGPOOL_RUNTIME_DIR=/tmp/eggpool-m026-mobile.LDz7Jk` and `EGGPOOL_PID_FILE` set in the environment. The binary was rebuilt from the current worktree; the instance used deployment profile `public-invited`, host `127.0.0.1`, and port `11887`.

The captured log at `/tmp/eggpool-m026-mobile.LDz7Jk/live-server.log` contains exactly these two lines:

```text
2026-12-05T10:46:09.466500Z  INFO Rust development server listening address="127.0.0.1:11887"
2026-12-05T10:46:09.466570Z  INFO operator-public member rate default applies max_concurrent=2 max_requests_per_minute=30 max_tokens_per_second=20000
```

The second line is the M025 startup event and reports the code-owned defaults exactly. It carries no member name, identity, token, prompt, upstream URL, or key. The instance was stopped with the CLI (`eggpool --config ... stop` printed `Stopping server (PID 36194)... Server stopped.`); afterward no EggPool-named process or listener on port 11887 remained, and the runtime directory was removed.

## 5. Invariant review

- Defaults are exactly 2/30/20,000 and apply only when the selected source tier is entirely empty for a non-admin on `public-invited` or `public-paid`.
- A partial or full tier is preserved as configured; setting only one dimension does not inherit the other defaults.
- `local`, administrators, `resolve_rate_tier`, ADR-0016 funding-source selection, profile prerequisites, and existing user/instance budget semantics remain unchanged.
- The default is not a spend cap. No plan/profile assignment, budget rule, migration, configuration leaf, or durable limiter state is created.
- The request-rate check and downstream token/concurrency enforcement use the same resolved immutable admission snapshot.

## 6. Failure, cancellation, restart, and contention review

The resolver is pure and keeps no state. A restart re-derives the effective tier from the deployment profile, role, and stored source tiers; no migration reconciles anything. The snapshot is taken before reading the body and is retained for downstream enforcement, so a mid-flight profile change cannot change that request's selected ceiling. Existing minute/token bucket restart behavior and durable concurrency reservation behavior were not modified. The socket integration directly proves the request-rate limiter; it does not create a token-rate exhaustion or concurrency-contention scenario.

## 7. Migration and compatibility review

No schema, migration, configuration, or durable-window change. Existing operator-public instances gain the intended default when their selected source tier is empty. An explicit partial tier remains exact, including its unset dimensions. `local` instances and administrators remain outside the default.

## 8. Security review

The startup event contains only the three numeric default values and a fixed message. It contains no member name, identity, token, prompt, upstream URL, or key. The test fixture's inline key is a dummy test value. No credentials or request bodies are added to persistence or diagnostics.

## 9. Documentation and operations

The implementation plan named `docs/deployment.md`, `CHANGELOG.md`, and `architecture/deep-dive-on-prem-user-access.md`. The milestone worker did not edit those shared files and recorded the verbatim proposed deltas in section 9a instead; the parent then applied that exact text to `docs/deployment.md` (new subsection `### Operator-public member default rate tier`), to `architecture/deep-dive-on-prem-user-access.md` (appended to `### Funding-source rate ceilings`), and to `CHANGELOG.md` (`### Changed`). The section 9a text below is therefore the applied text, not only a proposal.

The exact public profile panel says: “When the selected rate tier is wholly empty, non-administrator members on this instance are limited to 2 concurrent requests, 30 requests per minute, and 20000 tokens per second. Any configured ceiling in the selected tier wins unchanged; for example, configuring only concurrency leaves request-rate and token-rate ceilings unset.” Its readiness text is “Readiness (does not block startup): designated default member profile: missing; instance budget rule: missing.” It also says “No spend cap is implied or provisioned. User and instance spend budgets remain separately operator-configured on Users and are visible on Usage.” Thus the absence of a default spend cap is stated on Profiles; explicit spend-budget configuration remains on Users and its usage view is Usage.

The startup event's exact message is `operator-public member rate default applies` with numeric fields `max_concurrent=2`, `max_requests_per_minute=30`, and `max_tokens_per_second=20000`. The live startup capture is recorded in section 4 and confirms these fields in the actual CLI log.

## 9a. Documentation deltas

The following verbatim documentation additions have been applied to the files identified in section 9.

### `docs/deployment.md`

Applied after the existing `## Member rate tiers` discussion and before `### Funding-source rate tiers and member spend order`:

> ### Operator-public member default rate tier
>
> On `public-invited` and `public-paid`, a non-administrator member whose selected source-specific rate tier is wholly empty receives code-owned ceilings of `max_concurrent = 2`, `max_requests_per_minute = 30`, and `max_tokens_per_second = 20000`. The default fills only a wholly empty tier. If any ceiling is configured in the selected tier, that tier is used exactly as configured; for example, a concurrency-only tier leaves request-rate and token-rate ceilings unset. `local` instances and administrators are unchanged.
>
> To replace the default, assign the member a profile with the intended rate tier; set the designated default member profile to use it for future members. A partial profile intentionally leaves its other dimensions unset. The default creates no profile assignment, budget rule, or spend cap. The Profiles page shows whether a designated default member profile and an instance budget rule exist; these are readiness indicators, not startup prerequisites. User and instance spend budgets remain separately configured on Users and visible on Usage.

### `CHANGELOG.md`

Added under `[Unreleased]` → `### Added`:

> - **Operator-public member rate defaults.** Non-administrator members on `public-invited` and `public-paid` instances now receive ceilings of 2 concurrent requests, 30 requests per minute, and 20,000 tokens per second when their selected source-specific tier is wholly empty. An explicit partial or full tier is used unchanged; `local` instances and administrators are unaffected. The Profiles page shows the default and profile/budget readiness, and startup emits a secret-free notice. No profile or budget rule is provisioned, no spend cap is implied, and no migration or configuration leaf is added.

### `architecture/deep-dive-on-prem-user-access.md`

Appended to `### Funding-source rate ceilings`:

> On an operator-public profile, each source-specific tier is resolved for a non-administrator before request-body reading. If the selected plan or prepaid tier is wholly empty, the effective tier is the code-owned default: 2 concurrent requests, 30 requests per minute, and 20,000 tokens per second. A partial tier is used exactly as stored; unset dimensions do not inherit the default. Administrators and `local` instances are unchanged. The request-rate check and the token/concurrency consumers share the same admission snapshot, while ADR-0016 still selects the funding source. This default is not a spend cap and does not create profile or budget state.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Residual test-evidence limitation: the focused socket proof exercises request-rate admission, not token-rate exhaustion or concurrency contention. | The test evidence does not directly force those limits; this is a limitation of exercised scenarios, not a known implementation gap. | Add focused path-level tests only if direct token-rate and concurrency-limit evidence is required beyond the shared-snapshot wiring and existing owner tests. |

## 11. Roadmap disposition

M025 is closed; the next dependency may proceed. The source plan's `Status` is `implemented`. The plan requires the refusal to keep a valid, positive recovery header and does not state a particular number; the observed `Retry-After: 2` is the existing limiter's refill-derived value under unchanged limiter semantics, so no limiter-semantics change was required or made. The documentation deltas are applied, and both the live startup capture and full verification matrix are complete.

## 12. Registry updates

The implementation-plan `Status:` line was changed from `ready` to `implemented`; no other plan text was changed. This closure record was factually corrected to `closed`. In the same change set, the parent session reconciled `plans/registry.md` and the section-12 cell in `plans/subsystems/public-deployment-roadmap.md`; this worker did not edit either file. The implementation change set is committed as `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378`.
