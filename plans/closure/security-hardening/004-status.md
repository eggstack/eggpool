# Security Hardening Milestone 004 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/security-hardening/004-personal-credential-scope-enforcement.md

Source subsystem roadmap:

- plans/subsystems/security-hardening-roadmap.md#milestone-4--personal-credential-scope-enforcement

Repository baseline reviewed: 52dbd62be5a4440633d528bce5deed08ab476094 (reviewed on macOS arm64; Darwin 25.6.0).

Implementation commits or pull requests:

- dc79492f — stored agent-scope mapping and enforcement regression coverage

## 1. Executive finding

M004 is closed. Stored scopes gate personal agent credentials by endpoint family, with typed refusal for a missing required scope; sessions and legacy shared keys retain their existing authority, and unknown routes remain ordinary 404s.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Required-scope mapping is exhaustive for the gated path family. | rust/src/identity.rs:328-355; focused on_prem_sessions run | pass | Path-to-scope authority is code-owned and does not change token issuance. |
| Narrowed credentials receive typed denial without backend execution or scope echo. | focused on_prem_sessions and server_auth runs; rust/src/identity.rs:328-355 | pass | Full and narrowed-scope cases are covered by the serial test targets. |
| Sessions, legacy keys, and unknown paths retain their prior behavior. | focused on_prem_identity and server_transport runs | pass | No access is removed from currently issueable full-scope credentials. |

## 3. Production implementation evidence

The stored credential scope is now consulted at the one agent-credential gate. No credential is newly issued, no privilege is granted, and no currently issueable credential loses its prior access.

## 4. Verification executed

### Commands run

```bash
cargo test --manifest-path rust/Cargo.toml --test on_prem_sessions -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_auth -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_identity -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

### Results

on_prem_sessions: 17 passed; server_auth: 2 passed; on_prem_identity: 7 passed; server_transport: 19 passed. The serial workspace suite exited 0.

## 5. Invariant review

Agent-token authority is identity-bound to its stored scope. Browser sessions and legacy shared keys do not pass through the agent-scope restriction, and unknown paths remain 404.

## 6. Failure and recovery review

A missing scope fails closed with a typed 403 before backend execution. No asynchronous, persistence, or retry path is added. Existing identity persistence tests passed.

## 7. Migration and compatibility review

No issuance, token format, schema, session behavior, legacy-key behavior, or route vocabulary changed. The mapping only activates persisted scope data already present.

## 8. Security review

No scope value is reflected, logged, or persisted in the denial. The test matrix uses synthetic credentials and contains no real secrets.

## 9. Documentation and operations

The documented path-to-scope contract remains owned by the security deep dive and API reference. No operator-facing permission selector was added.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
No unresolved findings.

## 11. Roadmap disposition

M004 is closed; the security-hardening roadmap remains active due to blocked M006/M008 and conditional M007.

## 12. Registry updates

M004 is marked implemented/closed in its plan, roadmap, and registry, committed with this closure record.
