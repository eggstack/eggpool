# Public Deployment Milestone 013 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/public-deployment/013-invitation-provisioning.md

Source subsystem roadmap:

- plans/subsystems/public-deployment-roadmap.md#milestone-13--invitation-provisioning

Repository baseline reviewed: 4d7c41dc

Implementation commits or pull requests:

- `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378` — the M013 invitation provisioning: migration v81, the invitation intake, the administrator issue and revoke surface, and the public acceptance path.

## 1. Executive finding

M013’s invitation intake is implemented: operators can issue and revoke invitations, and invitees can create a member once through the public acceptance path. The credential is stored as selector plus digest; claim, member creation, address-link retention, consumption, and acceptance audit commit in one transaction. Focused evidence, the full workspace/tooling matrix, and required documentation/changelog updates are recorded below.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Operator-public intake may be registration or invitations; required origin and mail prerequisites fail closed; invitation config defaults off and is restart-required. | rust/src/config.rs:483-515,1120-1125; rust/src/deployment.rs:82-110,169-181; rust/src/config_reload_policy.rs:935-940; deployment_profile (16 passed). | pass | |
| Invitation-only does not mount open registration; /site/invite is profile/config gated and listed as an exact public-site path. | rust/src/server/mod.rs:1507-1511,1629-1634; rust/src/server/middleware.rs:397-433; architecture/overview.md:177-195. | pass | Route/auth targets are covered by the parent-supplied full workspace matrix in §4. |
| Admin issue/list/revoke require an administrator and CSRF; issue/revoke actions are audited. | rust/src/server/dashboard/invitations.rs:20-30,68-135; rust/src/registration.rs:560-562,675-692; rust/src/server/mod.rs:1671-1673. | pass | Service coverage is in on_prem_invitations (5 passed). |
| Only selector and digest are persisted; migration constraints, deferred consumed-user FK, checksum, and runtime manifest are present. | rust/assets/db/migrations/0081_member_invitations.sql:1-26; rust/assets/db/migrations/checksums.json:83; rust/assets/runtime-manifest.json:54; on_prem_invitations:191-222. | pass | database_compatibility: 15 passed; build_manifest: 4 passed. |
| Acceptance binds to the stored address and atomically creates exactly one ordinary member, retains its address link, assigns selected/default profile, consumes the claim, and audits. | rust/src/registration.rs:735-855; rust/tests/on_prem_invitations.rs:224-343. | pass | Claim uses the existing row helper; see §5 nuance. |
| Replay, wrong, expired, revoked, or malformed credentials do not create a member; refusal is generic. | rust/src/server/registration.rs:743-749; rust/tests/on_prem_invitations.rs:250-259,347-450. | pass | |
| Public writes validate sessionless CSRF before the bounded per-peer invitation budget; capacity returns 429 with Retry-After 900. | rust/src/server/registration.rs:688-729; rust/src/registration.rs:43,224,179-187; rust/tests/on_prem_invitations.rs:478-496; AGENTS.md:200-207. | pass | |
| Delivery is synchronous; failed delivery removes the undelivered invitation and returns a typed error. | rust/src/registration.rs:475-602; rust/tests/on_prem_invitations.rs:453-475. | pass | |
| Existing registration behavior remains with invitations off; no-default-features parity is checked. | public_registration (17 passed); deployment_profile (16 passed); no-default cargo check/clippy results in §4. | pass | |
| Required focused validation and full/tooling matrix are represented honestly. | Focused results, restart-classification oracle correction, and full workspace/tooling matrix in §4. | pass | The parent-supplied workspace and tooling results are recorded in §4. |
| M013 deployment-guide and changelog updates. | `docs/deployment.md`: new `### Invitations` subsection and updated `registration.invitations_enabled` key row; `CHANGELOG.md`: M013 entry under `[Unreleased]` → `### Added`. | pass | Deltas applied by the parent session. |
| No new member-creation implementation, no change to identity.rs::create_member_with_fence, and no CLI invitation command. | rust/src/registration.rs:827,980,1114,1452; rust/src/identity.rs:736; git diff check recorded in §5; rust/src/cli.rs search found no invitation command. | pass | Assignment wording about identity.rs is clarified in §5. |

## 3. Production implementation evidence

Migration 0081 adds member_invitations with selector/digest, address/profile/inviter, expiry, consumption and revocation facts, consistency checks, a one-live-invitation-per-address index, and an expiry index (SQL lines 1-26). The consumed_user_id foreign key is DEFERRABLE INITIALLY DEFERRED, allowing the invitation claim and new user to satisfy referential integrity at commit.

RegistrationService issues a configured-base-URL link and awaits mail; failed sends are compensated by deleting the unconsumed row (rust/src/registration.rs:475-602). Acceptance looks up a live selector/digest, validates the normalized address, claims the invitation, inserts the retained pending-registration link, calls the existing member-row helper, and records acceptance in the same transaction (rust/src/registration.rs:735-855). The dashboard exposes list/create/revoke routes; the public page and submit handlers are mounted only for the invitations intake arm.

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

### Focused M013 commands run

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --test on_prem_invitations -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test deployment_profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
~~~

### Focused M013 results

- Formatting, both strict Clippy runs, and no-default-features check: exit 0.
- Focused serial tests: on_prem_invitations 5 passed; public_registration 17 passed; deployment_profile 16 passed; database_compatibility 15 passed; build_manifest 4 passed; all 0 failed.

### Restart-classification oracle correction

M013 added the restart-required configuration leaf `registration.invitations_enabled`. The restart-classification oracle enumerates restart-required leaves, so it required a row for this leaf. `tests/fixtures/runtime/compatibility-observations.json` gained `{"disposition":"restart_required","path":"registration.invitations_enabled"}` immediately after the `registration.enabled` row. `rust/tests/runtime_lifecycle_r005.rs` now counts 198 observations, of which 134 are restart-required; the R005 target reports 14 passed. Precedent: `registration.base_url` was added to the same oracle by commit `5c652075`.

## 5. Invariant review

The intake configuration defaults invitations off; local remains unchanged. Invitation acceptance creates only an active member, not an administrator or role-bearing account. The invitation uses the existing registration.rs::create_member_row helper already used by self-service registration (accept call at line 827; other calls at 980 and 1114); no second creation implementation was added. Clarification: the assignment’s shorthand that all member creation “still goes through identity.rs::create_member_with_fence” is not literally true of this codebase: that function is the administrator path (identity.rs:736), while M013’s binding plan requires reusing the existing public-intake helper. The intended no-new-path stop condition is satisfied.

Stop-condition checks: (1) no new member-creation helper/path was introduced; acceptance reuses create_member_row. (2) git diff and cached diff for rust/src/identity.rs both returned exit 0 (unchanged). (3) no invitation command was found in rust/src/cli.rs; runtime.rs’s only invitation search match is a PublicInvited profile test, not a CLI command. Invitation credentials remain selector+digest only; the address is immutable at acceptance; the route stays profile-gated; unauthenticated writes retain CSRF-before-throttle ordering.

## 6. Failure and recovery review

Acceptance claims the still-live invitation with a guarded update and performs pending-row insertion, member creation, pending-row consumption, and audit before the enclosing transaction commits; errors roll the claim and member writes back together. The database constraint defers the consumed-user FK until commit. Replay, expiry, revocation, wrong token, and address tampering are exercised in the focused target. No separate simultaneous-accept stress result was supplied; the guarded update and single SQLite transaction are the implementation boundary.

Issue commits the invitation/audit before SMTP. A process failure in that interval can leave an outstanding unsent row; it expires inert or the operator can revoke and reissue. A reported send failure deletes the row; the failure-path test observes zero rows. The per-process throttle resets on restart, consistent with the existing registration limiter.

## 7. Migration and compatibility review

Migration 0081 is append-only; checksums.json contains its entry and runtime-manifest.json reports schema_migration_count 81. database_compatibility and build_manifest passed. AGENTS.md:50, architecture/overview.md:393, and architecture/deep-dive-database.md:21 now report versions 1-81 and 81 checksum entries. invitations_enabled defaults false and is restart-required; public-invited accepts either intake arm, while the public base URL remains required and enabled invitations require usable email. Existing invitation-disabled registration tests passed. No down migration is included; schema history is forward-only.

## 8. Security review

The raw token is created for delivery and appears in the invitation URL query; it is not persisted, audited, or rendered on the admin page. The integration test confirms the selector/digest pair and checks raw-token absence; audit assertions show no address in audit target IDs. Sessionless double-submit CSRF is checked before the five-attempt/15-minute Invite budget; overflow returns 429 and Retry-After: 900. Invalid invitation states share one refusal page, status, and message. Admin mutation handlers require CSRF and an administrator. EggPool middleware reads request.uri().path() only (rust/src/server/middleware.rs:10); server.access_log is explicitly unimplemented (rust/src/server/mod.rs:105). Operator ingress must not log query strings; this boundary warning belongs in operator documentation.

## 9. Documentation and operations

The route topology and v81 migration census are updated in architecture/overview.md:177-195,393; rust/config.example.toml documents invitations and the mail/base-URL requirements at lines 70-82; AGENTS.md:200-207 records the intake security rules. The parent applied the required deployment-guide and changelog deltas: docs/deployment.md now has a `### Invitations` subsection and an updated `registration.invitations_enabled` key row; CHANGELOG.md contains the M013 entry under `[Unreleased]` → `### Added`.

### 9a. Applied documentation delta

Applied by the parent session. docs/deployment.md now carries the `### Invitations` subsection covering invitation lifecycle and acceptance, selector-and-digest-only storage (never a raw token), the ingress-log caveat, the per-peer throttle, and that delivery is not atomic with acceptance; the `registration.invitations_enabled` key row is updated. CHANGELOG.md now carries the M013 entry under `[Unreleased]` → `### Added`.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| None | No unresolved implementation, documentation, migration, or security finding was identified in the reviewed M013 scope. | None identified. | No corrective action. |

## 11. Roadmap disposition

Milestone closed; the implementation, focused evidence, full workspace/tooling matrix, and applied documentation and changelog deltas support the next dependency proceeding.

## 12. Registry updates

The implementation-plan status line is now implemented. The parent session reconciled plans/registry.md and the section-12 cell in plans/subsystems/public-deployment-roadmap.md in the same change set. This worker did not edit either file.
