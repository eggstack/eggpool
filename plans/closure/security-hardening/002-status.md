# Security Hardening Milestone 002 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/security-hardening/002-security-configuration-truthfulness.md

Source subsystem roadmap:

- plans/subsystems/security-hardening-roadmap.md#milestone-2--security-configuration-truthfulness

Repository baseline reviewed: 52dbd62be5a4440633d528bce5deed08ab476094 (reviewed on macOS arm64; Darwin 25.6.0).

Implementation commits or pull requests:

- dc79492f — reserved-setting diagnostics, secret-file checks, and regression coverage

## 1. Executive finding

M002 is closed. Reserved security/access-log settings remain parseable for compatibility and are reported truthfully when non-default; secret-bearing configuration-file permissions are checked without exposing values. The reload classification contract remains unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Reserved keys remain parseable and report only non-default values. | rust/src/config.rs:3317-3340; rust/src/config.rs:4087-4113; focused config run | pass | The test pins default and non-default behavior for all five settings. |
| Inline-secret file-permission warning is bounded and secret-free. | rust/src/config.rs:3342-3344; focused config and server_transport runs | pass | The 43-test config suite and 19-test transport suite pass; no secret value is emitted. |
| Examples and operator guidance do not claim reserved controls are enforced; reload policy is unchanged. | Focused cli_contract run; scripts/validate_release_docs.py; full tooling suite | pass | Release-document validation and the full tooling suite pass; no reload-policy edit was made. |

## 3. Production implementation evidence

The five reserved settings are still accepted by the configuration structures. Startup warnings distinguish non-default reserved values and the configuration-file permission warning checks metadata without reading secret contents. No configuration leaf or runtime behavior was added.

## 4. Verification executed

### Commands run

```bash
cargo test --manifest-path rust/Cargo.toml --lib config -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test cli_contract -- --test-threads=1
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

### Results

config: 43 passed; server_transport: 19 passed; cli_contract: 7 passed. Release-doc validation exited 0. The full tooling suite passed: 605 passed, 1 skipped.

## 5. Invariant review

No parsed security key silently implies an unenforced runtime control. Compatibility parsing and reload classification remain intact; warnings name settings and never interpolate values or file contents.

## 6. Failure and recovery review

Startup remains successful with reserved values set. The permission path is metadata-only and does not read raw configuration into diagnostics. No async failure or persistence path was changed.

## 7. Migration and compatibility review

Serde fields remain parseable; no reload/restart classification, schema, protocol, or dependency change was made by this milestone closure.

## 8. Security review

The file-permission and warning paths remain secret-free. No credentials, tokens, prompts, bodies, raw IPs, or usernames were included in evidence.

## 9. Documentation and operations

The release-doc validator passed against the existing operator docs. This closure changes only plans/ records and does not claim additional security controls.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
No unresolved findings.

## 11. Roadmap disposition

M002 is closed; the security-hardening roadmap remains active while M006/M008 are blocked and M007 is conditional.

## 12. Registry updates

M002 is marked implemented/closed in the plan, roadmap, and registry, committed with this closure record.
