# Public Production Milestone 10 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/010-security-hardening-closure-and-decision-gates.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-10--security-hardening-closure-and-decision-gates`

Repository baseline reviewed: `8510386a` (security-hardening closure commit `32edcb9d`, schema corrective `6c1758a7`), schema head v88.

Implementation commits or pull requests:

- `32edcb9d` — close `security-hardening` M001–M005, M007, and M009 with closure records, keep M006 and M008 blocked with decision briefs, and update the security-hardening roadmap and registry.
- `6c1758a7` — public-deployment M063 paired schema corrective; it is unrelated to the verification disposition but records the current schema head.
- `355a5a4d` and `8510386a` — record the public-presentation and payment-boundary closures that follow this milestone; no verification claim in this record depends on them.

## 1. Executive finding

Milestone 010 is closed. The implemented `security-hardening` milestones were verified against their own acceptance criteria, and each disposition is recorded:

- `security-hardening` M001, M002, M003, M004, M005, and M009 are **closed** through their records under `plans/closure/security-hardening/`.
- `security-hardening` M007 is **conditionally closed** through `plans/closure/security-hardening/007-status.md`: the repository-side unit comparison and HTML response-header evidence pass, but the disposable Linux systemd service-start and served-request evidence was not run on this macOS host.
- `security-hardening` M006 and M008 remain **blocked** with current, secret-free decision briefs at `plans/closure/security-hardening/006-decision-brief.md` and `plans/closure/security-hardening/008-decision-brief.md`. No implementation, ADR, advisory exception, dependency change, or installer/update change was made for either.

The focused security tests, the strict default and no-default gates, the serial workspace suite, the tooling suite, the release-doc validator, the release-workflow validator, and the dependency-policy gate all pass on this tree. The live PostgreSQL migration and parity assertions were not run because no PostgreSQL test service is configured and `EGGPOOL_TEST_POSTGRES_URL` is unset; that limitation is recorded below.

No runtime behavior, schema migration, configuration leaf, protocol, route, dependency, advisory policy, installer, or service-unit behavior changed in this milestone. The change set is verification and planning records only.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Verify every implemented `security-hardening` milestone against its own acceptance criteria and close only the passing ones | `plans/closure/security-hardening/001-status.md`, `plans/closure/security-hardening/002-status.md`, `plans/closure/security-hardening/003-status.md`, `plans/closure/security-hardening/004-status.md`, `plans/closure/security-hardening/005-status.md`, `plans/closure/security-hardening/007-status.md`, `plans/closure/security-hardening/009-status.md` | pass | Each record carries a requirement-to-evidence matrix, production evidence, commands and results, invariant, failure, compatibility, and security review, and a truthful disposition. |
| `security-hardening` M001 provider request credential-header exclusion | `rust/tests/coordinator_c013.rs` (5 passed), `rust/tests/server_transport.rs` (19 passed) | pass | Cookie and Cookie2 are excluded before provider submission on finite, streaming, and compact inference; Authorization and the existing blocked-header policy remain intact. |
| `security-hardening` M002 security configuration truthfulness | `rust/tests/config.rs` / `--lib config` (43 passed), `server_transport` (19 passed), `cli_contract` (7 passed), release-doc validation, tooling suite | pass | Inert security and access-log settings report a typed secret-free warning; examples and operator docs match the runtime; secret-bearing file permission warnings print no value; serde compatibility and reload classification are unchanged. |
| `security-hardening` M003 authentication event audit | `--lib security_events` (5 passed), `database_compatibility` (15 passed), `server_auth` (2 passed), `on_prem_admin_ui` (25 passed) | pass | One additive migration and a bounded metadata-only event writer feed an administrator-only view; no credential, prompt, body, IP address, or username is stored. |
| `security-hardening` M004 personal credential scope enforcement | `on_prem_sessions` (17 passed), `server_auth` (2 passed), `on_prem_identity` (7 passed), `server_transport` (19 passed) | pass | A persisted agent-token scope governs endpoint access with a typed `403`; legacy shared keys and browser sessions keep their exact access, and no asynchronous or retry path was added. |
| `security-hardening` M005 CI workflow pinning and least privilege | `tests/tooling/test_workflow_hygiene.py`, `tests/tooling/test_release_supply_chain.py` (23 passed together), `scripts/validate_release_workflow.py` (pass, 52 actions, 13 jobs), full tooling suite (626 passed, 1 skipped) | pass | Every covered action reference is SHA-pinned, every workflow declares top-level permissions, and the text-based hygiene guard fails on reintroduction. |
| `security-hardening` M007 service-unit and HTTP response hardening | `operations_o009` (9 passed), `server_auth` (2 passed), `on_prem_admin_ui` (25 passed), `server_transport` (19 passed); disposable Linux systemd qualification | partial | Repository-side unit/header evidence passes; the disposable-host systemd service start and served request are not run, so the milestone is conditionally closed. |
| `security-hardening` M009 credential memory hygiene | `--lib config` (43 passed), `provider_transport` (36 passed), `cargo deny check advisories bans licenses sources` (passed), locked release build recorded by the M009 closure record | pass | The three configuration-owned credential fields use a redacted zeroizing wrapper with unchanged TOML round-tripping; ADR-0011's partial scope is preserved. |
| `security-hardening` M006 decision inputs are current, secret-free, and explicit; it stays blocked | `plans/closure/security-hardening/006-decision-brief.md`; `plans/subsystems/security-hardening-roadmap.md`; `plans/registry.md` | pass | The brief records the signature mechanism, key custody and rotation, installer/update refusal, and why checksum-only is not equivalent; no mechanism was selected and no implementation was authorized. |
| `security-hardening` M008 decision inputs are current, secret-free, and explicit; it stays blocked | `plans/closure/security-hardening/008-decision-brief.md`; `cargo tree -i russh` (resolves `russh v0.62.7`); `cargo deny` (passed under the existing disposition) | pass | The brief records the pinned Eggress 1.0.12 and `russh` 0.62.7 facts, the advisory exceptions, and the three acceptable paths; no exception was added, extended, or removed, and no dependency changed. |
| Full formatting, strict Clippy, default and no-default check, serial workspace suite, tooling suite, release-doc validation, and whitespace check pass | Section 4 | pass | `cargo fmt --check`, strict Clippy, no-default check and strict Clippy, the serial workspace suite (137 test binaries reported `ok`), `pytest tests/tooling/` (626 passed, 1 skipped), release-doc validation (7 docs, pass), and `git diff --check` all exited 0. |
| Live PostgreSQL migration and schema-parity assertions | none | not run | No PostgreSQL test service is configured and `EGGPOOL_TEST_POSTGRES_URL` is unset; the managed PostgreSQL targets return early without a live database, so live migration, parity, and concurrent assertions were not executed in this pass. |
| Write the `public-production` M010 closure record and update its plan, roadmap, and registry consistently | `plans/implementation/public-production/010-security-hardening-closure-and-decision-gates.md` (`Status: implemented`); `plans/subsystems/public-production-roadmap.md` §4 and §12; `plans/registry.md` | pass | See Sections 11 and 12. |

## 3. Production implementation evidence

- No production implementation changed in this milestone. The change is the verification evidence and planning state recorded here, in the seven security-hardening closure records, in the two decision briefs, and in the security-hardening roadmap, public-production roadmap, and registry.
- The security-hardening closure records and their implementation statuses were committed as `32edcb9d`. The implementation evidence they rely on is already present in the named source files and tests: `rust/tests/coordinator_c013.rs`, `rust/tests/server_transport.rs`, `rust/tests/cli_contract.rs`, `rust/tests/on_prem_sessions.rs`, `rust/tests/on_prem_admin_ui.rs`, `rust/tests/on_prem_identity.rs`, `rust/tests/database_compatibility.rs`, `rust/tests/provider_transport.rs`, `rust/tests/operations_o009.rs`, `tests/tooling/test_workflow_hygiene.py`, and `tests/tooling/test_release_supply_chain.py`.
- `plans/closure/security-hardening/006-decision-brief.md` records that `rust/src/operations/update.rs` verifies a SHA-256 digest and `scripts/install.sh` verifies a checksum sidecar, neither verifies an independent signature, and no accepted ADR fixes the mechanism, custody, rotation, or unsigned transition.
- `plans/closure/security-hardening/008-decision-brief.md` records that `rust/Cargo.toml` exact-pins `eggress = "=1.0.12"`, `cargo tree -i russh` resolves `russh 0.62.7` through `eggress-transport-ssh 1.0.12`, and no accepted ADR permits vendoring a patched line or removing the default `ssh` feature.
- `deny.toml` and the dependency graph were not changed. The existing advisory disposition remains in place with its 2026-12-31 re-review boundary; M008 is not claimed resolved.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test coordinator_c013 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib config -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib security_events -- --test-threads=1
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
uv run python scripts/validate_release_workflow.py .github/workflows/release.yml
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

All commands exited 0 on the verified tree:

- Formatting, strict Clippy, the no-default check, and no-default strict Clippy are clean.
- Focused targets passed with these counts: `coordinator_c013` 5, `server_transport` 19, `--lib config` 43, `--lib security_events` 5, `cli_contract` 7, `server_auth` 2, `on_prem_sessions` 17, `on_prem_admin_ui` 25, `on_prem_identity` 7, `database_compatibility` 15, `provider_transport` 36, and `operations_o009` 9.
- The serial workspace suite passed with 137 test binaries reporting `test result: ok` and no failed binary.
- `cargo deny check advisories bans licenses sources` passed under the existing disposition; no exception was added or removed. `cargo tree -i russh` resolved `russh v0.62.7` through the Eggress stack.
- The focused workflow-hygiene and release-supply-chain tooling command passed 23 tests; `validate_release_workflow.py` reported `status: pass` for `.github/workflows/release.yml` with 52 actions and 13 jobs.
- The full tooling suite passed 626 tests with 1 skipped. Release-doc validation checked 7 documents and reported `status: pass`. `git diff --check` exited 0.
- The M009 closure record's locked release build result is retained as recorded there; the `cargo deny` gate was rerun in this pass and passed.
- Not run: the disposable Linux systemd service start and served request for `security-hardening` M007, and live PostgreSQL migration/parity assertions because `EGGPOOL_TEST_POSTGRES_URL` is unset.

## 5. Invariant review

- A closure record was written only after executed evidence passed. M001–M005 and M009 are closed; M007 is conditionally closed with the exact missing host evidence named; M006 and M008 remain blocked. No compilation-only closure is claimed.
- No closed record carries an unresolved critical or high finding. M006 and M008 are recorded as blocked decision gates with their own decision briefs and remain visible; they are not downgraded, waived, or presented as resolved.
- No advisory exception was added, extended, or removed. No checksum-only mechanism is presented as release-artifact signature authority.
- No historical closure record was rewritten. All new records and decision briefs are additive, and the closed roadmaps and accepted ADRs in other subsystems keep their scope.
- No runtime, schema, configuration, protocol, dependency, installer, update, or service-unit behavior changed in this milestone. `deny.toml`, `rust/Cargo.toml`, and `rust/Cargo.lock` were untouched.
- Evidence, records, diagnostics, and briefs are secret-free: no credential, token, prompt, body, raw IP address, or username is recorded; the M009 redaction tests use test-only sentinels.
- The repository-side M007 service-unit and header evidence is not treated as a systemd service start; the missing host qualification remains the named condition.

## 6. Failure and recovery review

- **Verification failure:** no required focused target, guard, or full gate failed on this tree; had one failed, that milestone would remain open or conditional and no closure claim would be recorded.
- **Host unavailability:** the disposable Linux systemd host for `security-hardening` M007 was unavailable on macOS. The milestone is conditionally closed with exact missing service-start and served-request evidence, risk, and future qualification named in its record and repeated here; it is not marked closed.
- **Flaky or environment-dependent test:** the focused targets and serial workspace suite completed without a flaky failure on the verified tree; no fixed sleep or weakened assertion was introduced.
- **Advisory or dependency gate:** `cargo deny` passed under the existing exceptions. No exception was changed and no dependency was updated because no accepted M008 resolution path exists.
- **Secret leak during evidence collection:** no closure record, decision brief, diagnostic, or test artifact contains a real credential, prompt, body, raw address, or username; no secret was committed.
- **Decision gap:** M006 and M008 required decisions outside this milestone's authority. They remain blocked with decision briefs; no mechanism, policy, or dependency was chosen.
- **Restart and contention:** this milestone changes no running behavior, so no production state exists to recover or clean up. The closure commit is atomic across the closure record, plan status, roadmap, and registry.

## 7. Migration and compatibility review

- No schema migration, configuration leaf, protocol change, route change, or dependency change was made. The current schema head remains v88 from the paired public-deployment M063 corrective, whose SQLite v88 rebuild and PostgreSQL v89 CHECK replacement are already committed and verified with `087/088` byte-identical.
- Closed historical closure records in `public-production`, `public-deployment`, and `security-hardening` are not rewritten. The new M010 record and the security-hardening closure records are additive.
- Plan statuses, roadmap statuses, and registry rows are updated only for the records written by this milestone and the security-hardening closure commit; `M006` and `M008` stay blocked and visible.
- Live PostgreSQL migration and parity assertions were not run in this pass; no claim of live PostgreSQL verification is made. The managed SQLite `database_compatibility` target passed 15 tests.
- Rollback of this documentation-only closure commit is safe; there is no runtime, schema, or dependency state to roll back.

## 8. Security review

- The verification evidence is secret-free. M001's cookie exclusion, M002's inert-setting warnings, M003's metadata-only event writer and administrator view, M004's typed `403` scope gate, M005's pinned workflows, and M009's redacted zeroizing fields were verified without recording a credential or customer datum.
- `cargo deny` passes under the existing advisory disposition, which still names the pinned `russh` stack; the unresolved advisories are not waived away and M008 remains blocked.
- `cargo tree -i russh` confirms `russh v0.62.7`; no unlocked dependency upgrade, vendoring, or feature removal was attempted.
- No new privileged surface, route, access log, CORS policy, or host validation was added. The intentional hardening differences of the production service unit were compared, not weakened.
- The M007 host start and served-request evidence is explicitly not claimed from macOS unit text; the condition remains open and visible.

## 9. Documentation and operations

- Closure records written under `plans/closure/security-hardening/`: `001-status.md`, `002-status.md`, `003-status.md`, `004-status.md`, `005-status.md`, `007-status.md`, and `009-status.md`.
- Decision briefs written under `plans/closure/security-hardening/`: `006-decision-brief.md` and `008-decision-brief.md`.
- Source implementation plan headers for `security-hardening` M001–M005, M007, and M009 are marked `implemented`; M006 and M008 remain blocked.
- `plans/subsystems/security-hardening-roadmap.md` and `plans/subsystems/public-production-roadmap.md` §4 and §12 record the closure sweep, the conditional M007 disposition, and the blocked decision gates.
- `plans/registry.md` records the closed security-hardening rows, the M006/M008 blocked rows with decision briefs, the public-production M010 closure, and the current summary.
- Operator documentation requires no new claim: no new security guarantee is published beyond the executed evidence, and no host systemd start is stated as observed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | `security-hardening` M006 remains blocked on release-artifact signature authority, key custody, rotation, and installer/update refusal. | The release artifact is verified only by a checksum resolved through the same serving origin; an accepted independent signature mechanism does not exist. | Accept a signature-authority ADR, provision signing-key custody and rotation, implement installer and updater refusal, and add failure-path verification. The decision brief at `plans/closure/security-hardening/006-decision-brief.md` records the constraints and rejected shortcuts. |
| medium | `security-hardening` M008 remains blocked on the `russh` advisory resolution. | The pinned Eggress 1.0.12 stack resolves `russh v0.62.7` with expiring advisory exceptions rather than an upstream release or accepted ADR path. | Obtain an Eggress release permitting `russh >=0.65` and requalify SSH proxy behavior, or accept an ADR for a patched vendored line or for removing the default `ssh` feature. The decision brief at `plans/closure/security-hardening/008-decision-brief.md` records the exact versions and paths. |
| low | `security-hardening` M007's disposable Linux systemd service-start and served-request evidence has not been run. | Runtime service startup and served headers under systemd remain unobserved; the conditional closure cannot be converted to a full closure from macOS unit text. | Run the disposable-host qualification: render/compare the unit, start the service, request an HTML and JSON path, confirm the baseline headers and their absence on JSON, and record a clean stop. Then update the M007 closure record. |
| low | Live PostgreSQL migration and schema-parity assertions were not run in this pass. | Live PostgreSQL migration behavior, constraint parity, and concurrent assertions are not re-verified on this tree; no live PostgreSQL claim is supported by this closure. | Run the managed PostgreSQL targets with a disposable PostgreSQL 17 service and `EGGPOOL_TEST_POSTGRES_URL` set, then record the results separately. |

## 11. Roadmap disposition

Milestone closed. The `security-hardening` closure sweep is complete as recorded: M001–M005 and M009 are closed, M007 is conditionally closed pending disposable Linux systemd evidence, and M006/M008 remain blocked with decision briefs. No accepted ADR or dependency change is needed to proceed with the remaining public-production work; `public-production` M011 and M012 are independent of these decision gates, while `public-production` M009 remains blocked on representative hardware and a PostgreSQL service. No closed scope is reopened by this milestone.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/implementation/public-production/010-security-hardening-closure-and-decision-gates.md`: `Status: implemented`.
- `plans/subsystems/public-production-roadmap.md`: §4 records the closed M010 sweep and its conditional and blocked outcomes; §12 row 10 is `closed` with this record linked.
- `plans/registry.md`: the public-production summary records public-production M010 closed; the public-production M010 row is `implemented` with its closure evidence; a `Recently closed` row records this closure record.
