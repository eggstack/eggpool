# Public Deployment Milestone 027 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/027-operator-public-startup-truth-for-ingress-and-origin.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-27--operator-public-startup-truth-for-ingress-and-origin`

Repository baseline reviewed: `4d7c41dc` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378` — the M027 operator-public startup ingress truth and the declared public origin.

## 1. Executive finding

The M027 runtime behavior and local acceptance evidence are implemented: operator-public listener posture is reported without proxy/credential data, `public-paid` now requires the existing declared public origin, and a live loopback subprocess test verifies canonical and sitemap URLs use that origin rather than the request `Host`. The implementation plan status is `implemented`.

The required operator documentation and changelog deltas have now been applied, and the parent-run full verification matrix is green. The implementation, required operator documentation, changelog entry, and full verification matrix are complete; M027 is closed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Warn for non-loopback operator-public listeners without declared trusted proxies; do not warn for local, loopback, or proxied listeners. | `rust/src/runtime.rs::should_warn_public_listener`; `runtime::tests::listener_posture_classifies_bind_scopes_and_warning_eligibility`; `rust/tests/deployment_profile.rs::serve_warns_once_only_for_public_non_loopback_without_a_proxy` | pass | Unit matrix covers local/invited/paid, loopback, wildcard, specific host, IPv4-mapped loopback, and proxy presence. Subprocess test observes one warning for wildcard public and none for loopback, proxied, or local cases. |
| Warning text is exact and contains no credential, proxy address, or header value. | `rust/src/runtime.rs::PUBLIC_LISTENER_WARNING`; warning test assertions | pass | Exact text is recorded in section 3. |
| `check-config` reports listener scope and proxy declaration without echoing the proxy peer or secrets. | `rust/tests/deployment_profile.rs::check_config_reports_the_resolved_profile`; `check_config_reports_wildcard_listener_without_echoing_proxy_or_secret` | pass | Assertions cover `Listener: loopback bind; trusted proxy: not declared` and `Listener: wildcard bind; trusted proxy: declared`; the configured proxy address and fixture billing token are absent. |
| `public-paid` requires the same `[registration].base_url` prerequisite as `public-invited`, with a named-key diagnostic and no secret disclosure. | `rust/src/deployment.rs::check_prerequisites`; `deployment::tests::paid_profile_requires_billing_and_public_origin_without_printing_the_secret`; `rust/tests/deployment_profile.rs::public_paid_requires_the_declared_origin` | pass | The existing `REGISTRATION_BASE_URL_PREREQUISITE` is reused; configuration load fails closed without the leaf and succeeds with it. |
| A configured paid profile serves canonical metadata and a sitemap from its declared origin, not a reflected `Host`. | `rust/tests/deployment_profile.rs::a_paid_profile_serves_a_sitemap_and_canonical_from_its_declared_origin` | pass | A real local server process returned both routes successfully; request `Host: attacker.example.test` did not affect either origin. |
| Ingress remains operator-owned; no TLS, ACME, certificate store, proxy, route, new config leaf, migration, or second origin was added. | Diff review of `rust/src/runtime.rs`, `rust/src/deployment.rs`, and `rust/tests/deployment_profile.rs`; no dependency, route, config-schema, or migration change in this implementation | pass | The warning instructs operators to terminate TLS externally; it does not implement TLS or alter `trusted_proxies` semantics. |
| Required operator documentation and changelog deltas. | `docs/deployment.md`; `docs/firewall.md`; `docs/upgrading.md`; `CHANGELOG.md` | pass | All required operator documentation and changelog deltas are applied; see sections 9 and 9a. |
| Full workspace verification and no-default-features matrix. | Parent-verified full matrix in section 4. | pass | Strict Clippy, no-default-features check, full serial workspace suite, tooling checks, and release-document validation pass; see section 4. |

## 3. Production implementation evidence

- `rust/src/runtime.rs` classifies the bind scope without echoing a specific address, summarizes whether a trusted proxy is declared, and emits the exact warning only when the resolved profile is operator-public, the listener is non-loopback, and the trusted-proxy list is empty.
- Exact warning: `Warning: inference credentials traverse this operator-public listener in clear text; terminate TLS in front of the instance and declare the proxy peer in [security].trusted_proxies.`
- `check-config` prints the listener summary beside the resolved profile and attested-account count. The serve path emits the warning in the foreground server process; detached startup uses that same verbose server path, avoiding a duplicate launcher warning.
- `rust/src/deployment.rs` adds a `public-paid` check for the existing `[registration].base_url` and reuses the existing named prerequisite diagnostic. There is no second origin source.
- The paid-profile subprocess test uses the real local HTTP listener and checks both `/site` canonical metadata and `/site/sitemap.xml` against the declared origin while sending an attacker-controlled `Host` header.
- The implementation commit is recorded above.

## 4. Verification executed

### Focused M027 commands run

~~~bash
cargo test --manifest-path rust/Cargo.toml --test deployment_profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib runtime::tests::listener_posture_classifies_bind_scopes_and_warning_eligibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib deployment::tests::paid_profile_requires_billing_and_public_origin_without_printing_the_secret -- --test-threads=1
rustfmt --check --edition 2024 --config skip_children=true rust/src/runtime.rs rust/src/deployment.rs rust/tests/deployment_profile.rs
git diff --check
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
~~~

### Focused M027 results

- Serial `deployment_profile` target: 16 passed, 0 failed. This includes paid-profile origin refusal, both `check-config` listener summaries, warning emission counts, and live paid-profile canonical/sitemap requests.
- Focused listener posture unit test: 1 passed, 0 failed; 411 filtered out.
- Focused paid-profile origin unit test: 1 passed, 0 failed; 411 filtered out.
- Scoped `rustfmt --check` on the three M027 Rust files: exit 0.
- `git diff --check`: exit 0.
- Parent's `cargo fmt --all -- --check` exits 0; see the full matrix below.
- Parent's strict workspace Clippy passes with default features and with `--no-default-features`; see the full matrix below.
- The parent-run full workspace, no-default-features, release-document, and Python tooling checks are complete; results follow.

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

- The runtime continues to accept HTTP and does not terminate TLS; ingress and TLS remain operator-owned.
- The warning does not block startup and states no credential, request header, or proxy address.
- The single origin remains `[registration].base_url`; the live test confirms request `Host` is not reflected into canonical or sitemap URLs.
- `local` behavior remains warning-free. Loopback and declared-proxy public configurations are covered as warning-free cases.
- Existing prerequisite evaluation remains the fail-closed authority; no new route, config leaf, migration, or proxy interpretation was added.

## 6. Failure and recovery review

The warning is a startup diagnostic with no retained state and does not fail startup. The serve subprocess test checks it is emitted exactly once in the unproxied wildcard public case. A missing paid-profile origin is rejected by configuration loading with the existing prerequisite name. No task, retry, cache, persistence, cancellation, or recovery behavior changed.

## 7. Migration and compatibility review

No schema or migration change. Existing `public-paid` configurations without `[registration].base_url` now fail closed at startup/configuration resolution until the existing declared origin is supplied; this is the intended compatibility change. `local` behavior is unchanged. `docs/upgrading.md` now documents that the prerequisite is evaluated at config load and again when a generation is published, making the leaf restart-required and not applicable by reload.

## 8. Security review

The warning and listener summary disclose only transport posture and scope. The tests assert the proxy peer and fixture billing token do not appear in `check-config` output. The paid-site test confirms a hostile request `Host` does not influence public absolute URLs. No credential, raw request body, or secret value was added to persistence or logs. No TLS implementation or dependency was introduced.

## 9. Documentation and operations

The local end-to-end subprocess test exercised a paid-profile site and sitemap. No external production ingress or deployed instance was available or observed. The required documentation and changelog changes are applied in `docs/deployment.md`, `docs/firewall.md`, `docs/upgrading.md`, and `CHANGELOG.md`.

### 9a. Documentation deltas

The required documentation deltas are applied:

- `docs/deployment.md` now states that `public-invited` needs one intake arm (`[registration].enabled` or `[registration].invitations_enabled`) plus `[registration].base_url`, while `public-paid` needs `[registration].base_url`. It adds “The declared public origin” and “Ingress and TLS are yours” paragraphs, replaces the stale no-capability statement, and updates the email/self-registration section for the two intake arms, mount predicate, base URL key, invitations key, and an Invitations subsection.
- `docs/firewall.md` adds “Inference credentials over TLS”: `/v1` carries a credential on every request; EggPool does not terminate TLS; an operator-public listener exposes clear-text network transit unless a proxy terminates TLS; and the exact proxy peer IP belongs in `[security].trusted_proxies`.
- `docs/upgrading.md` adds “Operator-public instances”: `public-paid` requires the declared `[registration].base_url`, a missing value causes startup refusal naming the key, and the restart-required leaf cannot be applied by reload.
- `CHANGELOG.md` adds an `[Unreleased]` entry beginning “An operator-public instance states its ingress truth at startup.” covering the listener diagnostic and paid-profile origin prerequisite.

`architecture/deep-dive-deployment.md` was not edited; the plan calls for it only if it enumerates the prerequisites, which it does not.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| None | No unresolved implementation, documentation, verification, security, migration, or registry/roadmap finding remains for M027. | None identified. | No corrective action. |

## 11. Roadmap disposition

M027 is closed; the implementation, required operator documentation and changelog deltas, and parent-verified full verification matrix are complete. The next dependency may proceed.

## 12. Registry updates

The M027 implementation-plan status line is `implemented`. The parent session reconciled `plans/registry.md` and the `plans/subsystems/public-deployment-roadmap.md` section-12 cell in the same change set; this worker did not edit either file.
