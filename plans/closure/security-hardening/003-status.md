# Security Hardening Milestone 003 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/security-hardening/003-authentication-event-audit.md

Source subsystem roadmap:

- plans/subsystems/security-hardening-roadmap.md#milestone-3--authentication-event-audit

Repository baseline reviewed: 52dbd62be5a4440633d528bce5deed08ab476094 (reviewed on macOS arm64; Darwin 25.6.0).

Implementation commits or pull requests:

- dc79492f — bounded security-event writer, event vocabulary, and tests; 64010568 — typed persistence port follow-up

## 1. Executive finding

M003 is closed. Authentication and authorization outcomes have a bounded, non-blocking writer and durable aggregated storage; the administrator view is restricted, and the stored vocabulary excludes user-supplied secret material.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The writer is bounded and drop-tolerant; aggregation and retention behavior are exercised. | rust/src/security_events.rs:299-375; rust/src/security_events.rs:458-571; focused security_events run | pass | Five unit tests pass; event production does not synchronously block authentication decisions. |
| Rows are durable and remain compatible with the migration chain. | rust/assets/db/migrations/0067_security_events.sql:1; database_compatibility focused run | pass | Append-only migration history is retained; database compatibility target passes. |
| The administrator-only view and content-free event projection are covered. | Focused server_auth and on_prem_admin_ui runs; rust/src/security_events.rs:158-178 | pass | No username, token, credential, IP, prompt, request header, or body is a stored event field. |

## 3. Production implementation evidence

The bounded channel, writer, closed event/outcome vocabulary, retention pruning, and typed persistence boundary are present. The persisted rows are aggregates, not request-level audit payloads. No authentication decision or throttle limit was changed.

## 4. Verification executed

### Commands run

```bash
cargo test --manifest-path rust/Cargo.toml --lib security_events -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_auth -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

### Results

security_events: 5 passed; database_compatibility: 15 passed; server_auth: 2 passed; on_prem_admin_ui: 25 passed. The serial workspace suite exited 0.

## 5. Invariant review

Event records contain only closed codes, outcomes, principal categories, and aggregate counts. The bounded queue may drop under pressure rather than block an authentication path or grow without bound.

## 6. Failure and recovery review

Queue saturation is drop-tolerant; storage writes are batched by the supervised writer and retention pruning is bounded. Migration compatibility was exercised. No cancellation, lease, or stale-generation behavior was changed.

## 7. Migration and compatibility review

The event table uses the existing append-only migration chain, including 0067_security_events.sql. Authentication, CSRF, throttle, and gateway-audit export contracts remain unchanged.

## 8. Security review

The event schema and Debug implementation avoid credential, token, username, address, prompt, header, and body values. The admin/member test coverage passed; evidence is secret-free.

## 9. Documentation and operations

The security-event writer and admin audit surface remain documented at their owning modules. No new API shape or public route was introduced by this closure.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
No unresolved findings.

## 11. Roadmap disposition

M003 is closed. M004's credential-scope path remains its own milestone; the security-hardening roadmap stays active for M006/M008 and conditional M007.

## 12. Registry updates

M003 is marked implemented/closed in the plan, roadmap, and registry, committed with this closure record.
