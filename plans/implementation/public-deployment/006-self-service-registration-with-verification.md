# Public Deployment Milestone 006 — Self-service Registration with Optional Verification

Status: implemented

Repository baseline: `97262c81` plus the uncommitted M006/M007 decision set
in this worktree (schema head v71). The roadmap and registry already record the
2026-12-01 decisions this plan implements: standard SMTP with no provider
hardcoded, verification optional through an admin setting, resend and password
recovery in scope, username as the sign-in identity with email as a verified
attribute, and no decision record required for email delivery.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-6--self-service-registration-with-verification-and-abuse-control`
- `plans/subsystems/public-deployment-roadmap.md#5-target-architecture`
- `plans/subsystems/public-deployment-roadmap.md#6-dependency-graph`
- `plans/subsystems/public-deployment-roadmap.md#8-cross-cutting-requirements`
- `plans/subsystems/public-deployment-roadmap.md#9-verification-strategy`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 13: optional public profiles are opt-in and fail closed)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`,
  decision 1 (opt-in operator-public profiles), decision 2 (`local` remains
  canonical and unaltered), decision 6 (TLS termination, ingress, and abuse
  filtering stay operator-owned), and the security implications section.
- No new decision record. Email delivery was settled by explicit direction on
  2026-12-01: standard SMTP over operator configuration, no provider
  hardcoded, verification optional, and the roadmap's former email-delivery
  ADR requirement withdrawn. This plan must not introduce a provider SDK.

Primary class: capability

## 1. Objective

An operator-enabled, profile-gated registration path on the public site that
creates a real non-admin member from an emailed link when verification is on
and immediately when it is off, with resend and self-service password
recovery, without widening the administrator's authority, changing `local`
behavior, or putting an email or SMTP credential into the database.

## 2. Why this milestone is ready

The hard dependencies are closed. M001 (deployment profile selection and
fail-closed prerequisites) supplies `DeploymentProfile::resolve` and the
per-profile prerequisite check; M005 (public site surface) supplies the
profile-gated `/site` route group, the branding snapshot on the published
generation, and the state-aware early return in `authenticate`.

The design questions that blocked planning are answered and recorded:

- delivery is standard SMTP over operator configuration, with no provider
  hardcoded and no decision record;
- verification is optional and controlled from an admin setting;
- resend and password recovery are part of this milestone and share the
  verification token machinery;
- the username stays the sign-in identity; email is a verified attribute used
  for verification and recovery, so `/login`, personal credentials, and the
  account pages do not change shape.

This milestone is also the first that retires the
`DeploymentProfileError::Unimplemented` arm, for `public-invited` only.
Registration cannot be closed on a real instance while every operator-public
profile refuses to start, so `public-invited` gains a satisfiable
prerequisite set here and `public-paid` keeps the refusal until M007.

## 3. Current implementation evidence

**Identity and creation.** `rust/src/identity.rs` creates members through
`create_member_with_fence` and its wrappers. The fence requires an active
administrator, checks `normalized_username` uniqueness, calls
`transition_to_managed` so the first member moves `user_access_state` from
`admin_initialized` to `managed`, and writes `user_admin_audit` rows.
There is no non-admin creation path.

**Users table.** Migration `0055_user_identity.sql` defines `users` as
`id, username, normalized_username UNIQUE, role CHECK ('admin','member'),
state CHECK ('active','disabled'), password_hash, must_change_password,
created_at, updated_at`. Later migrations add `auth_epoch`. There is no
email column, so a verified email is new storage.

**Audit.** Migration `0060_user_admin_audit.sql` defines
`user_admin_audit(actor_id NOT NULL, action, target_kind, target_id,
created_at)` with no foreign key on `actor_id`. A reserved, non-user actor
literal is therefore representable without a schema change.

**Passwords.** `identity.rs` enforces `MIN_PASSWORD_BYTES = 12` and a
maximum, hashes with Argon2 behind `HASH_CONCURRENCY = 2` permits
(`HASH_SLOTS`), and `run_hash_worker` holds a permit until the CPU work
exits, even on cancellation. A registration flood that reaches hashing can
delay sign-in by at most the pool, so the abuse budget must refuse before the
hash is requested and a saturated pool must produce a typed refusal rather
than an unbounded wait.

**Sign-in throttling.** `rust/src/web_session.rs` keeps process-local
failure buckets keyed per username and per peer over a 15-minute window
(`LOGIN_WINDOW`), with `LOGIN_BUCKET_LIMIT = 2048` and eviction of the
oldest bucket at capacity. That eviction is acceptable for login failures and
is not acceptable for an unauthenticated signup path, where the roadmap
requires failing closed at capacity.

**CSRF.** `web_session::verify_csrf` takes a `Principal` and the admin
helper additionally requires the `eggpool_csrf` double-submit cookie. A
sessionless registration form has no principal, so it needs its own token
shape.

**Password reset.** `identity.rs::reset_password_with_fence` updates
`password_hash`, clears `must_change_password`, increments
`auth_epoch`, and revokes active `user_credentials` and `web_sessions`
in one transaction — but only with an administrator actor or a session fence.
A self-service recovery must reproduce those effects without the fence.

**Security events.** Migration `0067_security_events.sql` and its `0068`
rebuild define a closed eleven-value `event_code` CHECK. Adding a code
requires the table-rebuild pattern already used by `0068`.

**Instance settings.** `policy_state` is a singleton with a `revision`
and, since `0063`, a nullable `default_member_profile_id` added by
`ALTER TABLE ADD COLUMN`. That is the precedent for a nullable,
config-inheriting admin setting.

**Profile gate.** `rust/src/deployment.rs::check_prerequisites` returns
`MissingPrerequisite` when no enabled attested account exists and
`Unimplemented` otherwise, for both operator-public profiles. The
`Unimplemented` arm is the only reason a configured `public-invited`
instance cannot start today.

**Public surface.** `rust/src/server/mod.rs` mounts `/site` only when
`state.server.deployment_profile.is_operator_public()`;
`rust/src/server/middleware.rs::is_public_site_path` lists the four public
paths explicitly and `authenticate` returns early for them before the
access-state read. `rust/src/server/public_site.rs` renders landing and
pricing pages that link only `/login` and `/site/pricing`.

**Email.** There is no email code and no SMTP dependency anywhere in
`rust/src`. `getrandom = "0.3.4"` is available for token entropy, the
workspace minimum Rust version is 1.89, and `deny.toml` allows MIT and
Apache-2.0.

**Configuration patterns.** `config.rs` carries secrets as
`SecretString` with an `api_key` / `api_key_env` pair and validates the
`[public_site]` section with a pure function. The reload authority is
`config_reload_policy::disposition_for`, and the current census is 169
dispositions (64 live, 105 restart).

## 4. Invariants that must not regress

- `local` is unchanged: no registration route is mounted, no public path is
  reachable, no email is sent, and no existing default moves.
- The administrator fence is not widened: no public path can create an admin,
  change a role, disable a user, or reach an `/admin` route; admin CSRF and
  session checks are untouched.
- Attestation, eligibility, routing, wire, and the provider transport are
  untouched. `local` selection is unchanged.
- `FiniteRequest`, `CompactAdmittedRequest`, and the `/v1/models`
  response are unchanged.
- No credential, verification token, recovery token, or SMTP secret appears in
  diagnostics, logs, or retained telemetry. Tokens are stored as digests only.
- The SMTP password is a configuration secret through `SecretString`; it is
  never stored in SQLite and never rendered.
- A single SQLite writer and the existing publication transaction stay as they
  are. Registration and recovery writes never enter the inference hot path.
- Unauthenticated surfaces are bounded in memory and fail closed at capacity.
- Rust tests stay serial, strict Clippy stays clean with no allowlist, and
  `--no-default-features` still compiles and passes.

## 5. Scope

### In scope

- `[email]` and `[registration]` configuration sections with validation.
- An SMTP client behind a trait, exact-pinned, with rustls and no native TLS.
- Registration, verification, resend, and password recovery flows.
- A bounded pending-registration store and a digest-only token store.
- A bounded, fail-closed per-peer throttle for the unauthenticated routes.
- A sessionless CSRF shape for public forms.
- One nullable admin setting for verification, audited.
- Retirement of the `Unimplemented` arm for `public-invited`.
- Operator diagnostics, documentation, and guards.

### Explicitly out of scope

- Plans, pricing, metering, and settlement (M007).
- Email as a login identity, social login, OAuth, MFA, and passwordless login.
- CAPTCHA, proof-of-work, or any third-party anti-bot service.
- HTML mail, localisation, templates, inbound mail, bounce processing, and
  deliverability qualification.
- Registration approval queues, invitations, and per-domain allowlists.
- Any change to the admin creation path, the role model, or the credential
  model.

## 6. Required production changes

### 6.1 Configuration

Add a secret-bearing `[email]` section and a non-secret `[registration]`
section, both `deny_unknown_fields` and both with pure validators in the
`validate_public_site` style.

`[email]` leaves: `enabled`, `host`, `port`, `tls`
(`starttls` | `implicit` | `none`), `username`, `password`
(`SecretString`) or `password_env`, `from_address`, `from_name`, and
`timeout_s`. Validation: `port` is 1–65535; `timeout_s` is finite and
within 1–60; `username` and the password reference are both present or both
absent; `from_address` passes a bounded grammar with exactly one at-sign and
a non-empty domain; `tls = "none"` is accepted only for a loopback host,
because a credential on a cleartext non-loopback connection is a configuration
defect, not a choice.

`[registration]` leaves: `enabled` (default false),
`verification_required` (default true), and `base_url` (absolute http(s),
no credentials, no fragment; required when `enabled`). The base URL exists
because a verification link must not be built from the request's `Host`
header, which is attacker-controlled.

Reload classification: every new leaf is `RestartRequired`, following the
`[public_site]` precedent, so the mount-time read is safe. Twelve rows are
added to `config_reload_policy::disposition_for` and to
`tests/fixtures/runtime/compatibility-observations.json`, moving the census
from 169/64/105 to 181/64/117.

`rust/config.example.toml` gains a commented block for both sections, and
`rust/assets/runtime-manifest.json` is re-locked.

### 6.2 Storage

Migration `0072_registration.sql` (append-only):

- `policy_state` gains `registration_verification_required INTEGER CHECK
  (IN (0,1))`, nullable, where `NULL` inherits the configured baseline.
- `pending_registrations(id TEXT PRIMARY KEY, username TEXT NOT NULL,
  normalized_username TEXT NOT NULL UNIQUE, email TEXT NOT NULL,
  normalized_email TEXT NOT NULL UNIQUE, password_hash TEXT NOT NULL,
  created_at TEXT NOT NULL, expires_at TEXT NOT NULL, consumed_at TEXT,
  consumed_user_id TEXT)`, with an index on `expires_at` for the existing
  retention pass.
- `email_tokens(id TEXT PRIMARY KEY, selector TEXT NOT NULL UNIQUE, digest
  TEXT NOT NULL, purpose TEXT NOT NULL CHECK (purpose IN ('verify','recover')),
  pending_registration_id TEXT REFERENCES pending_registrations(id) ON DELETE
  CASCADE, user_id TEXT REFERENCES users(id) ON DELETE CASCADE, created_at,
  expires_at, consumed_at, CHECK ((pending_registration_id IS NULL) <>
  (user_id IS NULL)), CHECK (purpose = 'verify' = (pending_registration_id IS
  NOT NULL)))`, with an index on `expires_at`.
- No raw token column exists by construction. Only `selector` and
  `digest` are stored; the raw token is generated per request and lives only
  in memory.

Migration `0073_security_event_registration_codes.sql` rebuilds
`security_events` exactly as `0068` did, adding
`registration_throttled`, `verification_rejected`, and
`recovery_throttled` to the `event_code` vocabulary and copying every row.
Both migrations are registered in `rust/assets/db/migrations/checksums.json`;
the chain head moves to 73 and `rust/assets/runtime-manifest.json` records
`schema_migration_count: 73`.

### 6.3 Email delivery

New module `rust/src/email.rs`:

- `EmailSettings`, a resolved, secret-free-to-debug snapshot.
- `OutboundMessage` (recipient, subject, plain-text body) with a manual
  `Debug` that omits the body.
- `trait Mailer` with one async `send` method, so tests use a deterministic
  double and the SMTP implementation stays replaceable.
- `SmtpMailer` built on `lettre = "=0.11.24"` with
  `default-features = false, features = ["smtp-transport", "tokio1",
  "tokio1-rustls-tls", "builder"]` — MIT, MSRV 1.85, rustls with `ring` and
  `webpki-roots`, no native TLS and no OpenSSL.
- Connection and send are wrapped in the configured timeout. Authentication
  uses `username`/`password` when present; `tls = "starttls"` upgrades,
  `implicit` connects over TLS, `none` only reaches a loopback host.

Delivery is attempted from a spawned task with a bounded permit
(`MAIL_CONCURRENCY = 4`) and the configured timeout, after the response is
committed. The response is therefore independent of SMTP latency and identical
for an address that exists and one that does not. A failed send produces one
secret-free diagnostic and increments a bounded counter; the user's recovery
path is the resend endpoint, which issues a fresh token. No message body and no
token is persisted.

### 6.4 Registration, verification, resend, and recovery

New module `rust/src/registration.rs` owns every flow and every write:

- **Settings resolution.** Effective verification is the stored
  `policy_state` value when present, otherwise
  `[registration].verification_required`.
- **Create pending.** Validate the username with the existing validator,
  normalize and validate the email, reject a duplicate pending email or
  username, hash the password through the existing worker, and insert
  `pending_registrations` with a 24-hour expiry. When verification is off,
  skip the pending row and create the member directly through the same
  non-admin creation helper the verification path uses.
- **Issue token.** 32 bytes of entropy, hex-encoded as the raw token carried in
  the link; `selector` is the first 16 hex characters and `digest` is
  SHA-256 of the whole token. Verification tokens expire in 24 hours, recovery
  tokens in 60 minutes.
- **Verify.** One transaction consumes the token
  (`UPDATE ... WHERE consumed_at IS NULL`, then require one changed row),
  inserts the user as `member/active` with `must_change_password = 0`,
  applies `default_member_profile_id` exactly as the admin creation path
  does, runs `transition_to_managed`, marks the pending row consumed, and
  writes `user_admin_audit` rows. A username conflict consumes nothing and
  reports a typed conflict.
- **Resend.** Accepts only an email address, always answers identically,
  applies a 60-second per-address cooldown and a 10-per-hour per-peer limit,
  and invalidates any unconsumed verification token for that pending row before
  issuing a new one.
- **Recover.** Accepts only an email address, always answers identically,
  issues a recovery token for an active member, and applies its own cooldown.
- **Complete recovery.** One transaction consumes the token by selector and
  digest, updates `password_hash`, clears `must_change_password`,
  increments `auth_epoch`, revokes active `user_credentials` and
  `web_sessions` exactly as `reset_password_with_fence` does, and writes an
  audit row. The administrator path is not modified.

Verification, resend, and recovery share the token table, the digest rule, and
the throttle. The reserved audit actor for all three is the literal
`registration`, which matches no user id and is labelled as such on the audit
page; administrator actions keep their real actor id.

### 6.5 HTTP surface and abuse control

New module `rust/src/server/registration.rs` and routes mounted inside the
existing `if public_site` block, gated by `[registration].enabled`:

- `GET/POST /site/register`
- `GET /site/verify?token=`
- `POST /site/register/resend`
- `GET/POST /site/recover`
- `GET/POST /site/reset?token=`

The existing `/site` landing page gains a "Create an account" link beside the
sign-in link. `is_public_site_path` gains the five exact paths; the paths stay
out of `is_unconditionally_public`, so the profile gate remains the only way
they are reachable, and under `local` they are unmounted and answer 404.

Public forms use a sessionless double-submit token: a random
`eggpool_public_csrf` cookie (`HttpOnly`, `SameSite=Lax`, `Secure` when
the transport is secure, 30-minute lifetime) plus a hidden form field compared
in constant time. A mismatch is refused and records the existing
`csrf_rejected` security event. No principal is involved.

A new bounded throttle module keeps at most `REGISTRATION_BUCKET_LIMIT =
2048` buckets over the same 15-minute window, keyed per peer for registration,
resend, recovery, and reset, and **denies** at capacity instead of evicting —
the login limiter's eviction is the wrong behavior for an unauthenticated
write path. Initial limits: register 5, resend 10, recover 5, reset 10 per peer
per window, with the per-address resend cooldown on top. Refusals record
`registration_throttled` or `recovery_throttled` and return 429 with
`Retry-After`.

Body limits reuse the Axum default; no request may carry more than the form
fields, and every field is length-bounded before validation.

### 6.6 Admin settings

A `/admin/registration` page, following the existing admin pattern (CSRF,
`admin_only`, audit row, mutation redirect), shows: registration enabled
(config, read-only on the page), effective verification, whether email is
configured (host, port, TLS mode, from address — never the password), and the
pending-registration count from a bounded query.

One mutation: `POST /admin/registration` toggles the stored verification
override between inherit, on, and off. Turning verification on while email is
unconfigured is refused with an actionable message rather than accepted and
broken later. The write is audited as `registration_settings` with the
administrator as actor, and the page states that the change takes effect after
a restart, matching the reload classification.

### 6.7 Profile prerequisite and startup

`deployment.rs::check_prerequisites` changes for `PublicInvited` only:

- at least one enabled attested account (existing), **and**
- `[registration].enabled`, **and**
- `[email]` configured when verification is required.

When they hold, `public-invited` resolves and the instance starts. When they
do not, the existing typed `MissingPrerequisite` names the missing item.
`public-paid` keeps `Unimplemented` until M007, so the refusal arm remains
reachable and the M004 precedence test keeps its meaning.

`runtime.rs::check_config` prints a secret-free
`Registration: enabled (verification required)` or
`Registration: disabled` line and an `Email: configured` /
`Email: not configured` line beside the existing profile and public-site
lines.

### 6.8 Module and guard surfaces

New modules `email`, `registration`, and `server::registration` are
declared in `lib.rs` and named in the `AGENTS.md` Layout section, which the
architecture census requires. New SQL lives only in registration paths, never
in the publication or finalization transactions, so the
`db/hot_statements.rs` census is unchanged.

## 7. Ordered work packages

### Work package A — Configuration and validation

Intent: make email and registration explicit, validated, and inert by default.

Required changes: `[email]` and `[registration]` structs with
`Default`, manual secret-redacting `Debug` for `EmailConfig`, pure
validators, `deny_unknown_fields`, `config.example.toml` block, twelve
reload dispositions with fixture rows, and the re-locked runtime manifest.

Acceptance evidence: unit tests for every validator branch (port, timeout,
tls/loopback, from address, base URL, partial credentials); a config with
registration enabled and no base URL fails to load with a message naming the
leaf; `local` loads unchanged with neither section present.

### Work package B — Migrations and census

Intent: durable pending, token, and setting storage with a closed event
vocabulary.

Required changes: `0072_registration.sql` and
`0073_security_event_registration_codes.sql` as specified; checksums
entries; runtime-manifest re-lock; chain head 73 in `db/migrations.rs`,
`tests/build_manifest.rs`, and `tests/database_compatibility.rs`
(including the upgrade-span and last-version assertions).

Acceptance evidence: a v71 database upgrades to v73; the rebuild preserves
every `security_events` row and the new codes are accepted; the migration is
idempotent under interrupt and re-run; `database_compatibility` and
`build_manifest` pass.

### Work package C — Email module and dependency

Intent: one bounded SMTP client behind a trait, with the dependency gates
cleared.

Required changes: `lettre` exact pin with the feature set in 6.3; the
`Mailer` trait; `SmtpMailer`; timeouts; the spawned bounded send; the
secret-free diagnostic; dependency-gate evidence (`cargo deny check`,
`cargo tree -e features`, `cargo tree --duplicates`, locked release
build).

Acceptance evidence: a loopback TCP fixture that speaks minimal SMTP verifies
submission and message framing; a timeout and a connection refusal each produce
one diagnostic and no panic; no test reaches the network; the secret never
appears in `Debug` output.

### Work package D — Registration, verification, and resend

Intent: the create/verify/resend flows with digest-only tokens.

Required changes: settings resolution; pending creation; token issue and
consume; the verification transaction; username and email uniqueness handling;
resend invalidation and cooldown; audit rows with the reserved actor.

Acceptance evidence: verification creates an active member with the default
profile and `must_change_password = 0`; a second use of the same token fails;
an expired token fails; a duplicate username at verification fails without
creating a user; verification-off creates the member immediately; no raw token
is present in the database after any flow.

### Work package E — Password recovery

Intent: self-service recovery with the same revocation effects as an
administrator reset.

Required changes: recovery request and completion; token purpose binding;
`auth_epoch` increment; credential and session revocation; identical
responses for known and unknown addresses.

Acceptance evidence: recovery revokes an existing session and a personal
token; the old password stops working and the new one works; a verification
token cannot be used as a recovery token or the reverse; an unknown address and
a known address produce byte-identical responses.

### Work package F — Public surface and abuse control

Intent: the five routes, sessionless CSRF, and the fail-closed throttle.

Required changes: handlers and forms; `is_public_site_path` and the mount;
the public CSRF cookie; the bounded throttle with capacity denial; 429 with
`Retry-After`; body and field bounds; the landing-page link.

Acceptance evidence: every route answers 404 under `local` and under a
disabled registration setting; a form post without the matching cookie is
refused and records `csrf_rejected`; the throttle refuses at capacity rather
than evicting; a 429 response names a retry delay.

### Work package G — Admin settings page

Intent: the operator can see and change the verification policy.

Required changes: the page, the toggle mutation, the refusal when email is
unconfigured, the audit row, and navigation.

Acceptance evidence: a member session is refused; a valid admin CSRF mutation
changes the stored value and writes one audit row; the page renders no secret
and reports the effective value; the route appears in the dashboard navigation
and the route topology.

### Work package H — Profile start, diagnostics, docs, and guards

Intent: the milestone's operator-visible outcome and its durable evidence.

Required changes: `check_prerequisites` for `public-invited`;
`check-config` lines; `docs/deployment.md`, `architecture/overview.md`
(route topology and module list),
`architecture/deep-dive-on-prem-user-access.md`, `AGENTS.md`,
`CHANGELOG.md`; a new tooling guard.

Acceptance evidence: `eggpool check-config` with a fully configured
`public-invited` config reports the resolved profile and both new lines;
`serve` starts and `/site/register` answers; the guard fails if a public
route is missing from the topology or if a token table gains a raw-token
column.

## 8. Failure, cancellation, restart, contention semantics

- **SMTP unavailable or slow.** The response does not wait on it. A send
  failure is one secret-free diagnostic; the user can resend. With
  verification required and email unconfigured, the profile does not start, so
  the failure mode is startup, not a silent dead end.
- **Restart.** Pending registrations, token digests, and the setting survive.
  An in-flight send is lost; the token remains valid until expiry and the user
  can resend, which invalidates the old token and issues a new one.
- **Token races.** Consumption is a conditional `UPDATE` in the transaction
  that performs the effect; a losing request reads zero changed rows and gets
  "already used" without creating or modifying anything.
- **Username races.** `pending_registrations.normalized_username` and
  `users.normalized_username` are both unique. A conflict at verification
  consumes nothing and returns a typed conflict; a conflict at pending
  creation is a typed refusal.
- **Hashing contention.** The registration hash shares the two-permit pool with
  sign-in. The throttle refuses before hashing, and a saturated pool returns a
  typed refusal within a bounded wait rather than queueing indefinitely.
- **Throttle capacity.** At 2,048 buckets the limiter denies new keys; it never
  evicts a live bucket to admit an attacker.
- **Admin races.** The toggle is one conditional update on the singleton row
  with an audit row in the same transaction; two admins toggling concurrently
  produce two audited writes and one final value.
- **Cancellation.** A cancelled request leaves no partial user: the pending row
  and token commit before the send is spawned, and the send has no durable
  effect.

## 9. Compatibility and migration

- Additive only: two new nullable/`CREATE TABLE` statements and one table
  rebuild whose row set is preserved. No existing column changes type, no row
  is deleted, and `local` data is untouched.
- A database that never enables registration keeps empty tables; the retention
  pass deletes expired rows and no user-visible behavior changes.
- Configuration remains backward compatible: absent sections mean disabled and
  inherit, and an existing config loads unchanged.
- The stored override is nullable and inherits the configured baseline, so an
  operator who configures nothing sees the config default.
- The admin's existing creation path, role model, credential model, and CSRF
  behavior are unchanged; the public path is additive and separately fenced.
- Rollback is configuration: disabling `[registration].enabled` unmounts the
  routes. No destructive migration is required.

## 10. Required tests

New target `rust/tests/public_registration.rs` (serial), covering:

- registration with verification on creates a pending row, not a user, and the
  verification link creates an active member with the default profile;
- verification off creates the member immediately and sends no mail;
- token replay, expiry, wrong-purpose, and cross-user use all fail closed;
- a duplicate username or email is refused at the right step without a partial
  user;
- resend invalidates the previous token, honours the cooldown, and answers
  identically for unknown addresses;
- recovery revokes sessions and personal credentials, bumps `auth_epoch`, and
  accepts only its own token purpose;
- public form posts without the double-submit cookie are refused and record
  `csrf_rejected`;
- the throttle denies at capacity and returns `Retry-After`;
- under `local`, every registration route answers 404 and no mail is sent;
- the admin toggle requires admin and CSRF, writes one audit row, and refuses to
  enable verification without email;
- `public-invited` starts when its prerequisites hold and refuses with the
  named missing prerequisite otherwise.

Unit tests in `rust/src/email.rs` (validation, headers, secret-free
`Debug`, loopback SMTP fixture, timeout), `rust/src/registration.rs`
(normalization, token digest and selector, settings resolution, throttle
capacity), and `rust/src/deployment.rs` (updated precedence: invited resolves,
paid still unimplemented).

Updated existing targets: `tests/deployment_profile.rs` (`public-invited`
expectations and the new prerequisite), `tests/runtime_lifecycle_r005.rs`
(census 181/64/117), `tests/build_manifest.rs` and
`tests/database_compatibility.rs` (head 73), `tests/on_prem_admin_ui.rs`
(the new admin page and navigation), `tests/on_prem_budgets.rs` only if the
shared fixture changes.

New tooling guard `tests/tooling/test_registration_surface.py`: the five
routes appear in the router, `is_public_site_path`, and the architecture
route topology; `email_tokens` has no plaintext token column; the reserved
actor literal is used only by the registration module; no registration route
is listed as unconditionally public.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_registration --test deployment_profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
```

Plus the operator proof: an isolated `HOME` and config with
`public-invited`, one attested account, registration enabled, and a loopback
SMTP fixture; `check-config` then `serve`, exercise register, verify,
resend, recover, then `stop`.

## 12. Documentation updates

- `docs/deployment.md`: an "Email and self-registration" section — enabling,
  SMTP settings and the secret reference, the verification toggle, recovery,
  the base URL requirement, what the operator owns at the edge, and how to
  revert.
- `docs/model-limits.md`: unchanged unless the default profile note needs a
  cross-reference; state the outcome in the closure.
- `architecture/overview.md`: the five routes in the route topology and the
  three new modules in the review index.
- `architecture/deep-dive-on-prem-user-access.md`: a registration and
  recovery subsection covering the non-admin authority path, the reserved audit
  actor, and the token rules.
- `AGENTS.md`: module names and the unauthenticated-surface rule.
- `CHANGELOG.md` and `rust/config.example.toml`.

## 13. Acceptance criteria

1. With `local`, no registration route is reachable and `check-config`
   reports registration disabled.
2. With `public-invited`, one attested account, registration enabled, and
   email configured, the instance starts and serves the public site and the
   five routes.
3. With verification on, registration creates no user until the emailed link is
   visited; the link creates one `member/active` user with the default
   profile and `must_change_password = 0`.
4. With verification off, registration creates the same user immediately and no
   mail is attempted.
5. Every token is single-use, purpose-bound, and expiring; a replay, an expired
   token, and a cross-purpose token all fail without a side effect.
6. Resend invalidates the previous token and respects its cooldown; recovery and
   resend answer identically for known and unknown addresses.
7. Recovery revokes active sessions and personal credentials and invalidates
   the old password.
8. The unauthenticated routes are bounded and deny at capacity; a missing
   double-submit token is refused and recorded.
9. The admin page toggles verification, refuses to enable it without email,
   writes an audit row, and renders no secret.
10. No credential or token appears in a diagnostic, a log line, or a table
    column; the SMTP secret stays in configuration.
11. `public-paid` still refuses to start as unimplemented.

## 14. Stop conditions

Stop and report rather than improvise when:

- `lettre` or its transitive graph fails `cargo deny`, the license
  allowlist, or the locked release build, or requires a dependency whose
  maintenance or advisory posture is unclear;
- the `security_events` rebuild cannot preserve rows or a second subsystem's
  plan claims the same rebuild, so the two collide;
- making `public-invited` start requires weakening attestation, the profile
  gate, or any `local` default;
- the registration flow cannot be bounded without a durable queue (an outbox),
  which is a larger design than this plan authorizes;
- password recovery needs to change the administrator reset path;
- scope expands into plans, pricing, metering, or settlement.

## 15. Closure evidence required

- A requirement-to-evidence matrix covering every acceptance criterion and
  every work package.
- Commands run with their real results, labelled local or CI truthfully,
  including the serial suite, the dependency gates, and the tooling guard.
- The operator proof transcript: `check-config` output and the register →
  verify → resend → recover sequence against the loopback SMTP fixture, with
  secrets absent from the transcript.
- Migration evidence: v71 → v73 upgrade, the `security_events` row count
  preserved, and an interrupted re-run.
- Negative-security evidence: replay, expiry, cross-purpose, CSRF, throttle at
  capacity, enumeration-identical responses.
- A "does not claim" paragraph: no deliverability or provider-specific
  qualification, no anti-bot beyond the bounded budget, no email-identity
  login, no change to `local` or to `public-paid`.

## 16. Handoff notes

- Baseline is `97262c81` plus the uncommitted planning set; confirm the
  worktree before editing and preserve unrelated changes.
- Rust tests must run serial; the tooling suite is separate and must also pass.
- The `lettre` pin is exact, like every other third-party pin here. Do not
  add a second mail path and do not fall back to an HTTP provider API.
- The hashing pool is two permits shared with sign-in; do not raise it in this
  milestone, and do not hash before the throttle admits.
- The stored verification toggle is restart-required; the admin page must say
  so rather than implying a live change.
- Security-hardening M003 may also rebuild `security_events`; if it lands
  first, extend its vocabulary instead of repeating the rebuild, and record the
  reconciliation in the closure.
- The reserved audit actor `registration` is not a user id; do not create a
  user with that name, and keep the admin-created members' actor ids genuine.
