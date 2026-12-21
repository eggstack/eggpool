# Security Hardening Milestone 009 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/security-hardening/009-credential-memory-hygiene.md

Source subsystem roadmap:

- plans/subsystems/security-hardening-roadmap.md#milestone-9--credential-memory-hygiene

Repository baseline reviewed: 52dbd62be5a4440633d528bce5deed08ab476094 (reviewed on macOS arm64; Darwin 25.6.0).

Implementation commits or pull requests:

- dc79492f — zeroizing configuration secret wrapper and regression tests

## 1. Executive finding

M009 is closed within its deliberately partial boundary. The three configuration-owned credential fields use a redacted zeroizing wrapper; serialization/resolution remain compatible. This does not claim to zeroize environment variables, argv, transient header copies, request bodies, or database rows.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The server key, account key, and provider static-header value use the wrapper; Debug stays redacted and TOML round-trips. | rust/src/secret.rs:14-60; rust/src/secret.rs:72-83; focused config run | pass | Config unit tests passed; the sentinel is test-only. |
| Provider configuration resolution and transport use remain compatible. | focused provider_transport and config runs | pass | No runtime-facing format or command output contract changed. |
| The direct zeroize dependency satisfies license/source policy and locked release build. | cargo deny full policy gate; locked release build | pass | cargo deny passes with the existing advisory disposition; no advisory entry was changed. |

## 3. Production implementation evidence

SecretString wraps Zeroizing<String>, exposes only a narrow borrow operation, redacts Debug, and preserves serde serialization. The three authorized configuration fields use this type. No new secret-management crate was added.

## 4. Verification executed

### Commands run

```bash
cargo test --manifest-path rust/Cargo.toml --lib config -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test provider_transport -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check
cargo build --manifest-path rust/Cargo.toml --locked --release
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

### Results

config: 43 passed; provider_transport: 36 passed. cargo deny and the locked release build exited 0. The serial workspace suite exited 0.

## 5. Invariant review

Only configuration-owned copies in the three approved fields are claimed zeroizing. Debug remains redacted; TOML parsing/serialization and provider key resolution remain unchanged.

## 6. Failure and recovery review

The wrapper zeroizes on drop for the owned configuration copy. It does not promise to erase environment values, command-line arguments, transient HTTP header copies, request bodies, database rows, or every clone/copy outside these fields.

## 7. Migration and compatibility review

The Rust source field type changed under ADR-0011; TOML and runtime-facing contracts remain unchanged. The locked release build verifies the packaged graph.

## 8. Security review

Sentinel-only tests establish redaction and round-trip behavior. cargo deny exits 0 under the existing ignore list; this does not resolve the separate M008 advisory blocker.

## 9. Documentation and operations

The documented scope remains partial and explicitly excludes OS environment, argv, header, body, and database memory. No broader zeroization guarantee is made.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
No unresolved findings within M009's accepted scope.

## 11. Roadmap disposition

M009 is closed within the approved configuration-owned boundary. The security-hardening roadmap remains active for blocked M006/M008 and conditional M007.

## 12. Registry updates

M009 is marked implemented/closed in the plan, roadmap, and registry, committed with this closure record.
