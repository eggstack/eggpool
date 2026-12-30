# Security Hardening Milestone 007 — Closure Status

Status: conditionally closed

Source implementation plan:

- plans/implementation/security-hardening/007-service-unit-and-http-response-hardening.md

Source subsystem roadmap:

- plans/subsystems/security-hardening-roadmap.md#milestone-7--service-unit-and-http-response-hardening

Repository baseline reviewed: 52dbd62be5a4440633d528bce5deed08ab476094 (reviewed on macOS arm64; Darwin 25.6.0).

Implementation commits or pull requests:

- 5b212d2d — production service-unit hardening; dc79492f — drift and response-header regression evidence

## 1. Executive finding

M007 is conditionally closed. Repository evidence confirms the tracked and rendered production units retain the reviewed hardening set and HTML responses use the shared baseline headers; however, no disposable Linux systemd host was available, so service start and served-request evidence is not claimed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Tracked and rendered production units match the reviewed directives; removal of a directive is rejected by the guard. | rust/tests/operations_o009.rs:393-432; focused operations_o009 run | pass | Nine operations_o009 tests pass; this is repository comparison evidence, not a Linux service start. |
| HTML response headers are applied while JSON/static response behavior and no-store remain correct. | rust/src/server/dashboard/response.rs:114; focused server_auth, on_prem_admin_ui, and server_transport runs | pass | 2, 25, and 19 tests pass respectively. |
| Production service starts under supported Linux systemd and serves a request. | Disposable-host systemd service-start qualification | not run | No disposable Linux systemd host was available on macOS Darwin 25.6.0. |

## 3. Production implementation evidence

The tracked service unit and renderer carry the reviewed hardening policy, and the shared response helper covers HTML-producing paths. The source-level unit comparison, HTML/JSON/static header tests, and no-store assertions pass. Runtime startability on Linux was not observed.

## 4. Verification executed

### Commands run

```bash
cargo test --manifest-path rust/Cargo.toml --test operations_o009 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_auth -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

### Results

operations_o009: 9 passed; server_auth: 2 passed; on_prem_admin_ui: 25 passed; server_transport: 19 passed. The serial workspace suite exited 0. Disposable-host systemd service start and served request were not run.

## 5. Invariant review

The tracked unit is not weaker than its renderer, the system-call allowlist remains guarded, and every applicable HTML response carries the baseline header set. JSON/static responses do not acquire HTML-only headers; no-store remains unchanged.

## 6. Failure and recovery review

The code guard rejects unit drift and the tests exercise HTML/non-HTML response behavior. Linux startup failure, systemd version compatibility, and successful served-request recovery remain unverified because the required host was unavailable.

## 7. Migration and compatibility review

No authentication, session, CSRF, schema, configuration, or response-body behavior changed. Existing inline scripts remain; no script CSP was introduced.

## 8. Security review

Service hardening and response headers were reviewed through repository tests only. The absence of physical Linux service-start evidence is the named condition, not inferred success.

## 9. Documentation and operations

Unit ownership and restart guidance remain in the existing deployment documentation. Future qualification must use a disposable supported Linux systemd host and record the exact service start and a served request.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Linux systemd service-start and served-request evidence is unavailable | Runtime startup compatibility has not been observed on a supported Linux systemd host; the unit could still fail despite text parity. | Run the disposable-host qualification and record unit verification, service start/active state, served request, and clean stop before removing this condition. |

## 11. Roadmap disposition

M007 is conditionally closed with the exact operational evidence gap, risk, and future qualification named. The security-hardening roadmap remains active; M006/M008 remain blocked.

## 12. Registry updates

The plan uses terminal status implemented; the roadmap records conditionally closed with the host condition; the registry and this record carry the same disposition. No Linux evidence is claimed.
