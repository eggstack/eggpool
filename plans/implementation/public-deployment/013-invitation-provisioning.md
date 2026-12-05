# Public Deployment Milestone 13 — Invitation Provisioning

Status: implemented

Repository baseline: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-13--invitation-provisioning`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariant 13: an operator-public profile is inert unless selected and fully configured)
- `plans/000-long-term-specification.md#6-non-goals` (no IAM, no multi-organization tenancy, no ingress ownership)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md` (decision 1 authorizes the invited-public variant; decision 6 keeps TLS, ACME, WAF, and CDN out of EggPool)
- No new ADR as scoped. This milestone adds a second member-intake path inside the authorization the invited profile already declares. It introduces no authentication primitive, no session or fence change, no public wire contract change, and no reload-boundary change.
- Stop condition: if review classifies an unauthenticated acceptance route carrying an address-bound credential as a new authentication decision rather than an intake variant, write the ADR before implementing. The evidence that it is an intake variant is that acceptance issues no session and grants no authority: it runs the same non-admin member creation, the same reserved audit actor, and the same default-profile rule, and the visitor chooses their own password.

Primary class: capability

## 1. Objective

An operator can invite one person by email to become a member, and that person can accept once from a link, without open self-service registration being enabled. The invitation is single-use, expiring, revocable, address-bound, and stored as a selector and a digest. Issuing and revoking it require an active administrator and write an audit row. An operator-public instance that offers invitations but not open registration starts successfully instead of being refused for a prerequisite it does not need.

## 2. Why this milestone is ready

- M001 is closed: profile selection and the prerequisite set are one function, `deployment.rs::check_prerequisites`.
- M005 is closed: the public route group and its mount predicate exist, and the public site is a snapshot of published generation data.
- M006 is closed: the token store, the digest-only storage rule, the sessionless CSRF cookie, the fail-closed per-peer throttle, the pending-registration store, and the non-admin creation path all exist and are qualified by `rust/tests/public_registration.rs`.
- The prerequisite correction this milestone needs is a two-line change in one function, not a new validator.
- No hard dependency is outstanding. Interface dependency on the existing `Mailer` trait (`rust/src/email.rs`) is stable and already exercised by `rust/tests/smtp_delivery.rs`.
- Soft dependency on M012 only for display: an invited member inherits the default tier, and the invitation page names the profile it will grant.

## 3. Current implementation evidence

- **Intake is all-or-nothing.** `rust/src/deployment.rs::check_prerequisites` requires `config.registration.enabled` for `PublicInvited` and names `REGISTRATION_ENABLED_PREREQUISITE`. There is no invitation mechanism anywhere in the tree, so an invite-only public instance cannot start. The variant's own doc comment calls it a profile `whose accounts the operator still creates`, which contradicts the prerequisite the same file enforces.
- **Two stale operator documents.** `docs/deployment.md` still states that an attested account is refused because no operator-public capability ships, and `rust/config.example.toml` states that `public-invited` needs registration. Both predate M005/M006 and must be corrected by this milestone.
- **One mount group.** `rust/src/server/mod.rs` constructs `RegistrationService` only when `is_operator_public() && registration.is_enabled()`, and mounts exactly five paths as one group: `/site/register`, `/site/register/resend`, `/site/verify`, `/site/recover`, `/site/reset`.
- **Reusable token machinery.** `rust/src/registration.rs` holds `IssuedToken` (32 random bytes rendered as 64 hex characters; selector is the first 16 hex characters; digest is SHA-256 over the whole token), `split_token`, `sha256_hex`, and `normalize_email` (trim plus ASCII lowercase).
- **Reusable abuse control.** `RegistrationThrottle` is a bounded map of per-action, per-peer buckets: window 15 minutes, 2,048 buckets, fail-closed `AtCapacity`, with `ThrottleAction::{Register,Resend,Recover,Reset}` at 5, 10, 5, and 10 requests per window.
- **Reusable creation, not reusable administrator creation.** `registration.rs::create_member_row` inserts a `member` with `must_change_password = 0`, audits under `REGISTRATION_ACTOR`, and assigns `policy_state.default_member_profile_id` when one is set. `rust/src/identity.rs::create_member_with_fence` is the administrator path: it demands an active administrator or a valid session fence, sets `must_change_password = 1`, and cannot serve an unauthenticated acceptance.
- **The only address-to-member record.** `users` has no address column (`rust/assets/db/migrations/0055_user_identity.sql`). `pending_registrations` (`0072_registration.sql`) stores `email` and a unique `normalized_email`, and password recovery reads it. Its retention rule deletes only rows whose `consumed_at IS NULL`, which is deliberate: a consumed row outlives its expiry because it is the durable link from an address to a member.
- **No request URI is logged.** `server.access_log` is a reserved setting with no runtime effect and its own warning says access logging is not implemented; the authentication middleware reads `request.uri().path()` and never the query, and no server tracing call carries a request URI. A query-string credential therefore does not reach an EggPool log today. The operator's ingress log is outside EggPool's boundary (ADR-0013 decision 6) and must be configured not to record query strings.
- **Mail is fire-and-forget today.** `registration.rs::spawn_send` sends after the response is committed, under a four-permit semaphore, counting failures in `delivery_failures` and logging one secret-free category. It has no synchronous variant and reports nothing to the caller.
- **Audit shape.** `rust/assets/db/migrations/0060_user_admin_audit.sql` constrains `action` to 1-64 characters, `target_kind` to 1-32, and `target_id` to 1-128, with no foreign key, so an audit row can outlive a deleted invitation. An invitation id of 32 hex characters fits.
- **Guards that must move with the change.** `tests/tooling/test_registration_surface.py` pins the five-path census, keeps every path out of `is_unconditionally_public`, asserts selector-and-digest-only storage for the token table in `0072`, and asserts that `REGISTRATION_ACTOR` is referenced by `rust/src/registration.rs` alone. `tests/tooling/test_public_site_surface.py` pins the profile gate and the restart classification of each `[public_site]` leaf. `tests/tooling/test_config_surface_authority.py` pins classification of every configuration leaf. The route topology paragraph in `architecture/overview.md` must list every `/site/*` path.
- **Configuration.** `RegistrationConfig` carries `enabled`, `verification_required`, and `base_url`; `is_enabled()` requires a non-empty base URL. `registration.enabled`, `registration.base_url`, and `registration.verification_required` are `RestartRequired` rows in `rust/src/config_reload_policy.rs`.

## 4. Invariants that must not regress

- `local` remains the default and is unchanged: no new route, no new table read, no mail, no new configuration requirement.
- An operator-public profile still refuses to start rather than starting with a half-configured intake.
- An invitation never creates an administrator and never carries a role: every accepted invitation creates a `member`, and the single-active-administrator index remains the only authority for administrator existence.
- The invitation store holds a selector and a digest only. The raw token exists in memory and in the delivered link, and in no table, log, audit row, diagnostic, metric, or security event.
- An invitation is single use, expiring, revocable, and bound to one normalized address. Acceptance cannot redirect it and cannot change the address.
- Acceptance creates a member through the same row shape, the same reserved audit actor, and the same default-profile rule as registration. No second creation authority appears.
- The public refusal for an unknown, expired, revoked, or consumed token is indistinguishable: one page, one status, one message.
- Every unauthenticated write stays behind the sessionless CSRF cookie checked before the throttle, and behind a fail-closed per-peer budget.
- The public route group stays gated by the deployment profile and out of `is_unconditionally_public`.
- Migrations are append-only and every new file lands with its checksum entry and a re-locked runtime manifest.
- No credential, address, token, selector, digest, or password reaches a log, a diagnostic, an audit row, or a security event.

## 5. Scope

### In scope

- An append-only migration adding the invitation store, its constraints, and its indexes.
- `[registration].invitations_enabled`, its validation, and its restart classification.
- The prerequisite correction: an operator-public profile requires an intake path, not registration specifically.
- Administrator issue, list, and revoke surfaces under the dashboard, with CSRF, the admin fence, and audit rows.
- One public acceptance path, `/site/invite`, with a sessionless CSRF cookie and a per-peer budget.
- Synchronous delivery on issue, with a compensating delete and an audit trail when delivery fails.
- Member creation at acceptance, reusing `create_member_row` with an explicit optional profile.
- The address-to-member link that password recovery follows.
- Tests, guards, and operator documentation.

### Explicitly out of scope

- CLI invitation commands. Mail delivery is a published-generation fact bound to `RegistrationService`; the command-line path has no mailer today, and adding one would create a second delivery path with its own failure accounting and its own throttle story. If parity is required later, the decision to record is where delivery lives, not how the flags are spelled.
- Bulk, CSV, or domain-wide invitations; invitation quotas; waiting lists; approval queues; invitation campaigns.
- Inviting an address that already belongs to a member, re-inviting a disabled member, or changing an address after issue.
- Resend. Revoke and reissue is the only recovery for an undelivered or expired invitation.
- Any change to the administrator creation path, password policy, session semantics, or the forced-password-change rule.
- Email templates, branding of the invitation message, localization, or per-invitation copy.
- Any change to the paid profile's prerequisites, to settlement, or to the tariff.
- An automatic retention or deletion task for invitation rows (see section 8).

## 6. Required production changes

### Storage

- Append-only migration (v79, or the next free version if another milestone lands first) creating `member_invitations`: an id, a unique selector, a digest, the address and its normalized form, a nullable `profile_id` referencing `policy_profiles(id)`, `invited_by` referencing `users(id)`, `created_at`, `expires_at`, a nullable consumption pair, and a nullable revocation pair.
- Constraints: `expires_at` after `created_at`; the consumption pair is both present or both absent; the revocation pair is both present or both absent; a row is never both consumed and revoked.
- A partial unique index on the normalized address limited to rows that are neither consumed nor revoked, following the partial-index precedent of `users_one_active_admin`, so at most one live invitation exists per address.
- An index on `expires_at` for the operator listing.
- No raw token column and no insertion of a raw token, in the shape the existing guard already enforces for the verification table.
- `rust/assets/db/migrations/checksums.json` and `rust/assets/runtime-manifest.json` are re-locked together, and `rust/build.rs` fails until they agree.

### Configuration and prerequisites

- `rust/src/config.rs`: `RegistrationConfig` gains `invitations_enabled` (default false), `is_inviting()` meaning invitations are enabled with a non-empty base URL, and `has_intake()` meaning either intake is usable. Validation names the offending field, and a non-empty base URL stays mandatory for either intake because a link built from the request Host header is attacker-controlled.
- `rust/src/config_reload_policy.rs`: `registration.invitations_enabled` is `RestartRequired`, beside its three siblings.
- `rust/src/deployment.rs`: `PublicInvited` requires an intake path and names both arms in its prerequisite message; a distinct prerequisite is reported when invitations are enabled and `[email]` is not usable, because an invitation that cannot be mailed is a dead end the visitor never sees. `PublicPaid` keeps its own prerequisites and gains only the invitation-mail rule when it enables invitations. The `PublicInvited` doc comment is corrected to describe what the code enforces.
- `rust/config.example.toml`: the `[registration]` section documents `invitations_enabled`, and the stale claim that the invited profile needs registration is corrected.

### Service and wiring

- `RegistrationService` is constructed when `is_operator_public() && registration.has_intake()` rather than on `is_enabled()` alone.
- `ServerState::from_config` captures both intake facts (the existing `self_service` handle and a new `invitations_enabled` boolean). The router mounts the five registration paths only when the registration arm is present and mounts `/site/invite` only when the invitation arm is present, so the router reads resolved booleans rather than configuration; both leaves are restart-required, so a reload cannot change a mount.
- Invitation logic lives in `rust/src/registration.rs`. It must reuse `create_member_row`, `REGISTRATION_ACTOR`, `IssuedToken`, `split_token`, `normalize_email`, and the throttle, and the guard's reserved-actor rule then stays true. If the module becomes unreadable, the split must move `create_member_row` and `REGISTRATION_ACTOR` together and update that guard in the same change; a second creation helper is a stop condition.
- `create_member_row` gains an explicit optional profile id: when present it is used after an existence check, when absent the default member profile is resolved exactly as today. The registration call passes absence and keeps its behavior.

### Operations

- `issue(actor, address, profile_id, ttl)`: validate and normalize the address; refuse when it belongs to any user or to any retained pending row; refuse when a live invitation exists for it; refuse an unknown profile; generate a token; insert the row and the audit row in one transaction; then await delivery under the mail permit. On a delivery failure, delete the row in a second transaction and record the failure, so no undelivered invitation remains and the operator can retry immediately.
- `accept(raw_token, username, password)`: one transaction. Resolve the invitation by selector and digest with live predicates; validate the username and password through the existing helpers; refuse when the address is already claimed; insert the pending-registration row for the address; create the member; consume the pending row; consume the invitation with a guarded update that requires exactly one row to change; write the `create_user` and `accept_invitation` audit rows under the reserved actor. Nothing is written or spent when any pre-check fails.
- `revoke(actor, id)`: guarded update that requires a live row, plus an audit row. A consumed or already revoked row is refused rather than silently ignored.
- `list()`: live and recent rows with id, address, inviter, timestamps, and state. The digest is never rendered; the selector is not rendered because the operator has no use for it.

### Surfaces

- `GET /admin/invitations`: a form for an address and an optional profile, and a table of outstanding and recent rows with state and a revoke action, following the dashboard CSRF and admin conventions in `rust/src/server/dashboard/`.
- `POST /admin/invitations/create` and `POST /admin/invitations/revoke`: admin-fenced, CSRF-protected, audited.
- `GET /site/invite`: the acceptance form for a live token, asking only for a username and a password; the address is shown read-only. `POST /site/invite` consumes it.
- One generic refusal page and one status for unknown, malformed, expired, revoked, and consumed tokens.

### Security

- The sessionless CSRF cookie is validated before the throttle, as the existing handlers do.
- `ThrottleAction::Invite` becomes a fifth action with its own bucket key, five attempts per peer per 15-minute window; at capacity the surface answers 429 with `Retry-After: 900` instead of dropping silently.
- The acceptance page and its refusal carry no address, no token, and no statement about whether an invitation exists.
- The audit rows name the invitation id and the actor; they carry no address, because the address is personal data and the invitation row already holds it.
- The token travels in the query string of the link, exactly as the existing verification and reset links do. That is safe only while EggPool logs no request URI: `server.access_log` stays reserved and unimplemented, and if it is ever implemented it must exclude the query or redact the token before the line is written. The plan states the rule and the guard enforces the current fact.
- No password, token, selector, digest, or address appears in a tracing event, a diagnostic, a security event, or a status surface.

## 7. Ordered work packages

### Work package A — Durable invitation store

Intent: a single-use, address-bound credential with a record the operator can see.

Required changes: the migration, its checksums entry, the re-locked runtime manifest, and the row mapping type.

Acceptance evidence: a fresh database and an upgrade both migrate; the partial unique index refuses a second live invitation for one address while allowing a reissue after revocation; no column name suggests a raw token; `rust/tests/build_manifest.rs` and `rust/tests/database_compatibility.rs` pass.

### Work package B — Intake configuration and the prerequisite correction

Intent: an operator can choose open registration, invitations, or both, and the profile gate checks what the instance actually offers.

Required changes: the configuration field and its accessors, its restart classification, the prerequisite rewrite with both messages, the corrected doc comment, and the example configuration.

Acceptance evidence: with registration off and invitations on, `public-invited` resolves; with neither, it refuses naming both arms; with invitations on and no usable `[email]`, it refuses naming the mail requirement; with registration on and verification off, it resolves exactly as before. `rust/tests/deployment_profile.rs` covers every arm.

### Work package C — Issue and revoke with delivery

Intent: an administrator can send one invitation and can withdraw it, and an undelivered invitation never lingers.

Required changes: the issue and revoke operations, the synchronous send path with its permit and timeout, the compensating delete, the audit rows, and the administrator page and routes.

Acceptance evidence: a successful issue writes one row and one audit row and the message carries the link; a forced mail failure deletes the row, records the failure, and reports a typed error to the administrator; revoke makes acceptance refuse; a non-administrator and a missing CSRF token are refused with no row and no audit; the rendered page never shows a digest.

### Work package D — Acceptance

Intent: the invited person becomes an ordinary member in one transaction.

Required changes: the two `/site/invite` handlers, the fifth throttle action, the acceptance transaction, the pending-registration link, and the member creation call with its explicit profile.

Acceptance evidence: acceptance creates a member with `must_change_password = 0`, the stored or default profile, and a retained pending row; a replay, an expired row, a revoked row, and a wrong token all render the same refusal; a username conflict leaves the invitation live and creates nothing; the address is not editable and a second address cannot be supplied; the throttle answers 429 at the sixth attempt from one peer.

### Work package E — Documentation, guards, and closure evidence

Intent: the operator documentation stops contradicting the code, and the guards enumerate the new surface rather than being weakened.

Required changes: the deployment guide and example configuration, the route topology paragraph, the migration range in `AGENTS.md`, the changelog, the six-path census, the token-storage rule extended to the new migration, and the reserved-actor set kept to one module.

Acceptance evidence: every guard passes, and the census guard fails when `/site/invite` is unmounted or the mount predicate is loosened.

## 8. Failure, cancellation, restart, and contention semantics

- Issue spans two transactions around one network call. A process crash between the commit and the delivery attempt leaves a live row whose link was never sent; it expires inert and the operator page shows it as outstanding, so the remedy is revoke and reissue. This window is documented rather than hidden.
- A delivery failure deletes the row. The token is never retained, so no undelivered credential exists to be found later.
- Acceptance is one write transaction. A crash rolls it back entirely: no member, no consumed invitation, no pending row.
- Concurrent acceptances of one token: the guarded update admits exactly one, and the loser renders the generic refusal. The winner's member row and the invitation consumption commit or roll back together.
- A concurrent revocation during acceptance resolves to exactly one winner under the same guarding rule.
- Restart: rows survive, expiry is evaluated against stored timestamps, and no in-memory state is required. The throttle resets on restart, consistent with the existing limiter, and is documented.
- Reload: `registration.invitations_enabled` is restart-required, so a change cannot race an acceptance or change a mount.
- Contention: invitation writes are ordinary SQLite writes on the single gate; none of them hold the gate across a network call, and none of them occur inside a routing lock or a claim.
- Expired and revoked rows are kept as the operator's record and are inert at acceptance and at render. No retention task is added, because invitation volume is human-paced; a review that wants bounded deletion must decide the grace period rather than inherit one.

## 9. Compatibility and migration

- Additive table and additive configuration only. No existing table, index, CHECK vocabulary, or route changes shape.
- An absent `invitations_enabled` reads as false, so no existing installation starts exposing a new route after an upgrade.
- The invited-profile prerequisite widens from registration to an intake path. That can only turn a previously refused configuration into an accepted one; no configuration that starts today is refused after the change.
- `public-paid` prerequisites are untouched. Enabling invitations there adds only the invitation-mail requirement.
- Registration, verification, resend, recovery, and reset behave identically while `invitations_enabled` is false, including the existing tests.
- `PublicInvited` configurations that satisfy the old prerequisite still satisfy the new one, because registration remains an intake arm.

## 10. Required tests

- New target `rust/tests/on_prem_invitations.rs`: issue, list, revoke, accept, replay, expiry, wrong token, malformed token, address already claimed by a member, address already claimed by a retained pending row, username conflict leaving the invitation live, explicit profile versus default profile, no raw token in any table, the two audit rows, and the throttle.
- `rust/tests/deployment_profile.rs`: the corrected prerequisite matrix across both intake arms, the mail rule, and the unchanged `local` and `public-paid` arms.
- `rust/tests/public_registration.rs`: unchanged behavior with invitations off, and a shared-throttle test proving that an exhausted invitation bucket does not exhaust the registration bucket.
- `rust/tests/smtp_delivery.rs`: a deterministic double for a successful issue, a refused send, and the compensating delete.
- `rust/tests/database_compatibility.rs`: empty database and upgrade; the partial unique index and the CHECK constraints refuse a malformed row.
- `rust/tests/build_manifest.rs`: the new SQL file is in the checksum set and the counts agree.
- `rust/tests/on_prem_admin_ui.rs`: page render for an administrator, refusal for a member, refusal without CSRF, and no digest in the body.
- `rust/tests/public_site.rs`: `/site/invite` is mounted when inviting and absent under `local` and when invitations are off.
- `rust/tests/server_auth.rs`: the new path is not in the profile-blind set and requires the CSRF cookie before the throttle.
- Every prerequisite refusal message is asserted without printing a credential or an address.
- Tooling: `tests/tooling/test_registration_surface.py` moves to six paths and extends the token-storage rule to the new migration and table; `tests/tooling/test_public_site_surface.py`, `tests/tooling/test_config_surface_authority.py`, and the route topology guard pass.
- Guard: `server.access_log` stays reserved and unimplemented, no inbound handler reads `path_and_query`, and a refused acceptance response never echoes the presented token.
- Negative security: an acceptance attempt with a valid token but a different address supplied in the form is refused, and a token from one address cannot create a member for another.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test on_prem_invitations -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test deployment_profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test smtp_delivery -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_auth -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

Manual evidence for the closure record, against a real binary with an isolated home: start an invited-profile instance with registration off and invitations on, issue an invitation from the dashboard against an SMTP double or a local capture, accept it, sign in, and show the member row, the retained address link, and the two audit rows. Do not record an address, a token, or a mail credential in the closure record.

## 12. Documentation updates

- `docs/deployment.md`: replace the stale statement that no operator-public capability ships, document the two intake arms, the invitation lifecycle (issue, deliver, accept, revoke, expire), the single-use and address-bound rules, the mail requirement, the exact configuration keys, the absence of a CLI path, and the requirement that operator ingress must not record query strings. There is no separate public-deployment guide and no registration runbook today, so this file stays the single operator path.
- `architecture/overview.md`: the route topology paragraph gains `/site/invite` and the `/admin/invitations` routes, and the non-administrator creation authority note names the second intake.
- `rust/config.example.toml`: `invitations_enabled` with its default and the mail consequence.
- `AGENTS.md`: the migration range and, in the conventions list, the rule that an operator-public intake is either registration or invitations and that the invitation store holds a selector and a digest only.
- `CHANGELOG.md`: the new intake, the corrected prerequisite, and the two stale documents.

## 13. Acceptance criteria

- An operator-public instance with registration disabled and invitations enabled starts, serves `/site/invite`, and does not serve `/site/register`.
- An invitation issued by an administrator is delivered as one link, exists in storage only as a selector and a digest, and appears on the operator page as outstanding.
- Acceptance creates exactly one active member, who can sign in with the chosen password, holds the configured or default profile, and appears in the audit trail under the reserved actor.
- A second acceptance of the same link refuses with the same page as an unknown token, and creates nothing.
- Revoking an outstanding invitation makes acceptance refuse immediately, without a restart.
- An undelivered invitation leaves no row and no usable link, and the administrator sees a typed failure.
- `local` and every configuration with invitations disabled behave exactly as the baseline, including the existing registration tests.
- Every guard passes with the new paths enumerated rather than excluded.

## 14. Stop conditions

- Stop if acceptance needs a second member-creation implementation, a second audit actor, or a change to `identity.rs::create_member_with_fence`.
- Stop if acceptance cannot be a single transaction on the existing SQLite gate.
- Stop if the change starts touching session semantics, the login throttle, the forced-password-change rule, or the administrator creation path.
- Stop if the prerequisite correction would refuse a configuration that starts today.
- Stop if the new unauthenticated route cannot be added to the route census and to the profile gate without weakening either guard.
- Stop if review classifies the acceptance route as a new authentication decision; write the ADR instead of proceeding.
- Stop if mail delivery cannot be made observable to the issuing administrator without a second delivery path.

## 15. Closure evidence required

- Focused and full serial test results, labeled local or CI, with the no-default-features lint result.
- The prerequisite matrix for `local`, both invited arms, and paid, with the exact refusal messages.
- A migration run on an empty database and on a v78 upgrade, plus the checksum and manifest guards.
- The issue, deliver, accept, replay, revoke, expire, and undelivered sequences with row counts.
- The evidence that no raw token exists in storage, that the guard fails on a deliberate raw-token column, and that the reserved audit actor is still owned by one module.
- The two corrected operator documents named explicitly, with the stale sentences quoted as removed.

## 16. Handoff notes

- Rust tests run serially; run the focused targets before the workspace suite.
- The throttle is process-local and resets on restart; say so in the documentation rather than implying durability.
- The invitation link is built from the configured base URL, never from the request Host header.
- Keep the address out of audit rows, logs, and diagnostics even though the invitation row holds it.
- Do not add a second raw-token table, a resend path, or a CLI command in this milestone.
- Preserve the existing `pending_registrations` retention rule: a consumed row outlives its expiry because it is the only durable address-to-member link.
