# Public Deployment Milestone 006 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/006-self-service-registration-with-verification.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-6--self-service-registration-with-verification-and-abuse-control`

Repository baseline reviewed: `94694088` plus the closure change set in this
worktree, which adds `rust/tests/smtp_delivery.rs`, one request-level billing
test, the database-doc correction, and the operator-doc corrections of §9.

Implementation commits or pull requests:

- `5c652075` — self-service registration, SMTP delivery, the pending and token
  store, the public routes, the admin setting, and M007's settlement boundary.
- `94694088` — fail closed on an unreadable registration policy and document
  the recovery scope.
- No pull request. Verification is local (macOS arm64, Rust 1.89); no CI job
  ran for this change set.

## 1. Executive finding

A `public-invited` installation now starts and serves a working sign-up path.
An operator enables it with `[registration].enabled`, and the deployment
profile plus that flag mount the five routes; `local` mounts none of them. A
registration creates a durable pending row, and the emailed link — a 32-byte
token whose selector and SHA-256 digest are the only stored form — consumes it
in one transaction that creates a `member/active` user with the instance's
default member profile and `must_change_password = 0`. With verification off
the same user is created immediately and no mail is attempted. Resend and
self-service recovery share the token machinery and its per-peer, fail-closed
budget; recovery reproduces the administrator reset's effects (password,
`auth_epoch`, credential and session revocation) without widening the
administrator's fenced path. No credential, token, or SMTP secret reaches
SQLite, a diagnostic, or a rendered page.

The profile gate is now real rather than declarative: `check-config` resolves
`public-invited` and a served instance answers the five routes, while `local`
answers none of them and refuses recovery with `503` because no mailer is
configured. The milestone's one acceptance criterion that is not met as written
— `public-paid` still refusing as unimplemented — is superseded, not failed:
M007 removed the variant in the same change set, and
`DeploymentProfileError::Unimplemented` no longer exists anywhere in
`rust/src` (§13).

## 2. Requirement-to-evidence matrix

Every acceptance criterion of the plan's §13 and every work package of its §7
appears below.

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| §13.1 `local` mounts no registration route | `rust/tests/public_registration.rs::local_profile_returns_not_found_for_every_registration_route_without_writes_or_mail`; operator probe of a served `local` instance (`/site`, `/site/register`, `/site/recover`, `/site/verify?token=…`, `/site/reset`) | pass | Router-level assertion is `404`. On a served `local` instance all five answer `401`, because the authenticated router refuses before routing; both prove unreachability (§13) |
| §13.2 `public-invited` starts and serves the public site and five routes | `public_registration.rs::public_invited_requires_named_prerequisites_and_resolves_when_complete`; `check-config` on an isolated instance; served instance probe | pass | `check-config`: `Deployment profile: public-invited`, `Registration: enabled (no verification)`. Served: `/site` 200, `/site/pricing` 200, `/site/register` 200 with `username`/`email`/`password` fields, `/site/verify?token=…` 400 |
| §13.3 Verification on: no user until the link, then one member with the default profile | `public_registration.rs::verification_registration_is_pending_until_the_link_creates_a_default_profile_member` | pass | Pending row only before the link; `member/active`, default profile, `must_change_password = 0` after |
| §13.4 Verification off: the same user immediately, no mail | `public_registration.rs::verification_off_creates_the_member_immediately_and_sends_no_email` | pass | Recording mailer observes no message |
| §13.5 Tokens are single-use, purpose-bound, expiring | `public_registration.rs::verification_tokens_are_single_use_expiring_and_purpose_bound` | pass | Replay, expiry, cross-purpose, and cross-user all fail with no side effect |
| §13.6 Resend invalidates the previous link, honours its cooldown, and answers identically for known and unknown addresses | `public_registration.rs::resend_obeys_cooldown_invalidates_old_links_and_suppresses_address_enumeration`, `the_resend_form_is_reachable_and_announced_from_the_pending_page` | pass | Old selector stops verifying; both address classes produce the same response |
| §13.7 Recovery revokes sessions and personal credentials and invalidates the old password | `public_registration.rs::recovery_revokes_sessions_and_credentials_bumps_epoch_and_stays_owner_bound`, `recovery_is_cooldown_limited_per_member`, `recovery_on_a_mail_configured_instance_is_neutral_and_throttled` | pass | `auth_epoch` bumped; owner-bound; neutral and throttled per member |
| §13.8 Unauthenticated routes are bounded, deny at capacity, and refuse a missing double-submit token | `public_registration.rs::unauthenticated_throttle_fails_closed_when_its_bucket_table_is_full`, `public_server_checks_csrf_throttle_enumeration_and_admin_registration_settings`, `the_public_csrf_token_is_reminted_on_every_page_render`; operator probe | pass | Served instance refuses a body-less POST without the cookie with `422`; the bucket table denies rather than evicting |
| §13.9 The admin page toggles verification, refuses it without email, audits it, and renders no secret | `public_registration.rs::public_server_checks_csrf_throttle_enumeration_and_admin_registration_settings`, `verification_without_a_mailer_is_refused_before_anything_is_stored` | pass | Member refused; one audit row per mutation; the page omits the password |
| §13.10 No credential or token in a diagnostic, log, or table column; the SMTP secret stays in configuration | `rust/tests/smtp_delivery.rs` (four tests); `tests/tooling/test_registration_surface.py`; `rust/src/email.rs` unit tests | pass | Only `selector` and `digest` columns exist; the password never appears in headers, body, or `Debug` |
| §13.11 `public-paid` still refuses to start as unimplemented | — | superseded | M007 retired `DeploymentProfileError::Unimplemented` in the same change set; `public-paid` now refuses with a named missing prerequisite instead (§13) |
| §7 A — configuration and validation | `rust/src/config.rs` `[email]` and `[registration]` with typed validators; `tests/runtime_lifecycle_r005.rs::exact_r001_field_dispositions_are_ported` | pass | Census 187 total / 64 live / 123 restart-required; M006 contributed 13 restart-required rows |
| §7 B — migrations and census | `0072_registration.sql`, `0073_security_event_registration_codes.sql`; `tests/build_manifest.rs`; `tests/database_compatibility.rs` | pass | Additive tables plus one preserved-row rebuild; chain head moved 71 → 73 and to 74 with M007 |
| §7 C — email module and dependency | `smtp_delivery.rs::a_configured_mailer_authenticates_and_delivers_over_loopback_smtp`, `a_server_without_auth_fails_closed_instead_of_sending_unauthenticated` | pass | Exact `lettre` pin, rustls, no provider SDK, no network in tests |
| §7 D — registration, verification, resend | `public_registration.rs` (criteria 3–6 rows above) | pass | Digest-only tokens; audit rows carry `REGISTRATION_ACTOR` |
| §7 E — password recovery | `public_registration.rs::recovery_revokes_sessions_and_credentials_bumps_epoch_and_stays_owner_bound` and the two cooldown tests | pass | Administrator reset path unchanged |
| §7 F — public surface and abuse control | `public_registration.rs` criteria 1, 8 rows; `the_public_csrf_token_is_reminted_on_every_page_render` | pass | Five routes inside the existing public-site block |
| §7 G — admin settings page | `public_registration.rs::public_server_checks_csrf_throttle_enumeration_and_admin_registration_settings` | pass | `/admin/registration` at `rust/src/server/mod.rs:1493` |
| §7 H — profile start, diagnostics, docs, guards | `public_registration.rs::public_invited_requires_named_prerequisites_and_resolves_when_complete`; `tests/tooling/test_registration_surface.py`; `check-config` output | pass | Guard covers router, path list, topology, the no-plaintext-token rule, and the reserved actor |

## 3. Production implementation evidence

- `rust/src/config.rs`: `[email]` (`EmailConfig`, secret-redacting `Debug`,
  `timeout_s` bounded 1–60) and `[registration]` (`enabled`,
  `verification_required`, `base_url`), both `deny_unknown_fields` with pure
  validators; `tls = "none"` accepted only for a loopback host.
- `rust/src/email.rs`: `EmailSettings`, `OutboundMessage` (manual `Debug`
  that omits the body), the `Mailer` trait, and `SmtpMailer` on the exact
  `lettre` pin with rustls. Delivery is spawned after the response commits,
  under a bounded permit and the configured timeout.
- `rust/src/registration.rs`: `RegistrationService` with `register`,
  `verify`, `resend`, `recover`, `complete_recovery`,
  `set_verification_override`, `effective_verification`, `pending_count`;
  `RegistrationThrottle` with `check`/`retained`; `normalize_email`;
  `REGISTRATION_ACTOR`; and `create_member_row` as the non-admin creation
  path, which writes a `member/active` row with `must_change_password = 0`, runs
  `transition_to_managed`, applies the instance's default member profile when
  it has one, and audits every step under the reserved actor.
- `rust/src/server/registration.rs`: the five handlers, the forms, and the
  sessionless `eggpool_public_csrf` double-submit token.
- `rust/src/server/mod.rs:1451-1463`: the five routes mounted inside the
  existing operator-public block and gated by `[registration].enabled`;
  `rust/src/server/middleware.rs`: the paths added to `is_public_site_path`
  and deliberately not to `is_unconditionally_public`.
- `rust/src/deployment.rs`: the `PublicInvited` prerequisite set
  (attested account, registration enabled, email configured while verification
  is required), each refusal naming a configuration path.
- `rust/src/server/dashboard/admin.rs:1929-2020`: the admin page and its one
  audited mutation, including the refusal to require verification without a
  mailer.
- `rust/assets/db/migrations/0072_registration.sql`: `pending_registrations`,
  `email_tokens`, and the nullable `policy_state` verification override.
  `0073_security_event_registration_codes.sql`: the preserved-row
  `security_events` rebuild adding `registration_throttled`,
  `verification_rejected`, and `recovery_throttled`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo build --manifest-path rust/Cargo.toml
cargo build --manifest-path rust/Cargo.toml --locked --release
cargo deny --manifest-path rust/Cargo.toml check
cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test smtp_delivery -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --locked --no-fail-fast -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
```

Operator proof, on an isolated `HOME` with `EGGPOOL_CONFIG` pointing at a
`public-invited` configuration (one `redistribution_approved` account,
registration enabled, verification off, no `[email]`):

```bash
HOME=$TMP ./eggpool check-config
HOME=$TMP ./eggpool users bootstrap admin --password-stdin
HOME=$TMP ./eggpool serve
curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:18080/site/register
./eggpool stop
```

### Results

- `public_registration`: 16 passed, 0 failed.
- `smtp_delivery`: 4 passed, 0 failed.
- Unit tests: 7 in `rust/src/email.rs`, 8 in `rust/src/registration.rs`.
- The full serial workspace suite reports 104 `test result:` lines and 1448
  passed tests with zero failures and `--no-fail-fast`.
- `cargo check --no-default-features --all-targets`: 0 errors; the
  matching no-default Clippy run reports 0 warnings.
- `cargo deny check`: advisories, bans, licenses, and sources each report `ok`.
- The locked release build (`--locked --release`) succeeds.
- `build_manifest`: 4 passed, after re-locking the example-config digest this
  change set edited.
- Tooling suite: 306 passed, 1 skipped, 0 failed in 90.37 s, including
  `test_installer.py::test_quick_installer_harness_passes`. An earlier run of
  the same suite while the cargo suite was building hit that test's 180 s
  budget; the clean run is the recorded result.
- `check-config`, four configurations, all secret-free:

| Configuration | Result |
|---|---|
| `public-invited`, registration enabled, no email | loads; `Registration: enabled (no verification)`, `Email: not configured` |
| `local`, registration declared | loads; `Registration: declared, not mounted (the deployment profile is not operator-public)` |
| `public-paid`, no `[billing]` | refused: requires a valid `[billing].endpoint` |
| `public-paid`, loopback endpoint and token | loads; `Billing: configured (host=127.0.0.1, loopback http)` |

- Served `public-invited` instance: `/site` 200, `/site/pricing` 200,
  `/site/register` 200 (form present), `/site/verify?token=…` 400,
  `/site/recover` 503 (no mailer configured, so recovery is refused rather
  than silently accepting an address), `/` 303 to sign-in. A POST to
  `/site/register` without the double-submit cookie answers 422.
- Served `local` instance: all five registration paths answer 401.

No CI job ran. Every result above is local.

## 5. Invariant review

| Invariant (plan §4) | Evidence | Result |
|---|---|---|
| `local` unchanged: no route, no mail, no moved default | `local_profile_returns_not_found_for_every_registration_route_without_writes_or_mail`; served-instance probe; full suite | pass |
| The administrator fence is not widened | `public_registration.rs::public_server_checks_csrf_throttle_enumeration_and_admin_registration_settings` refuses a member session; the admin creation path and its CSRF are untouched | pass |
| Attestation, eligibility, routing, wire, transport untouched | No diff to those modules in `5c652075`; full suite | pass |
| `FiniteRequest`, `CompactAdmittedRequest`, `/v1/models` unchanged | Public shapes untouched; full suite | pass |
| No credential, token, or SMTP secret in diagnostics or telemetry | `smtp_delivery` four tests; `EmailConfig` and `OutboundMessage` `Debug`; guard test | pass |
| Tokens stored as digests only | `email_tokens` has `selector` and `digest` and no raw column; guard asserts it | pass |
| One SQLite writer and one publication transaction | No new transaction kind; registration SQL never enters publication or finalization | pass |
| Unauthenticated surfaces bounded and fail closed | `unauthenticated_throttle_fails_closed_when_its_bucket_table_is_full` | pass |
| Serial tests, strict Clippy, no-default parity | §4 commands | pass |

## 6. Failure and recovery review

- **SMTP unavailable or slow.** The response does not wait on delivery: the
  pending row and token commit first, the send is spawned after commit, and a
  failure is one secret-free diagnostic. A registrant whose message never
  arrives uses resend, which invalidates the previous selector.
- **Restart.** Pending rows, digests, and the stored override survive. An
  in-flight send is lost and the token stays valid until expiry.
- **Token races.** Consumption is a conditional update inside the transaction
  that performs the effect; a losing request changes zero rows and reports
  "already used" without creating or modifying anything.
- **Username and email races.** Both are `UNIQUE` on the pending table and
  `users`; a conflict at verification consumes nothing and keeps the link
  redeemable, which a test asserts.
- **Hashing contention.** The registration hash shares the two-permit pool with
  sign-in; the throttle refuses before a hash is requested.
- **Throttle capacity.** At 2,048 buckets the limiter denies a new key instead
  of evicting a live one.
- **Admin races.** The toggle is one conditional write on the singleton with
  its audit row in the same transaction.
- **Cancellation.** A cancelled request leaves no partial user: the durable
  work precedes the send and the send has no durable effect.
- **Retention.** Retention deletes only pending rows whose `consumed_at` is
  `NULL`, so a consumed row outlives its `expires_at`. That row is the only
  durable address-to-member link recovery can follow;
  `retention_keeps_a_consumed_registration_so_recovery_still_resolves`
  asserts it.

## 7. Migration and compatibility review

- Two append-only migrations. `0072` creates two tables and adds one nullable
  column by `ALTER TABLE ADD COLUMN`; `0073` rebuilds `security_events` in
  the `0068` pattern, copying every row and both indexes.
- No existing column changes type, no row is deleted, and `local` data keeps
  its shape. A database that never enables registration keeps empty tables.
- Both files carry `checksums.json` entries; `build_manifest` and
  `database_compatibility` were updated with the chain head.
- Rollback is configuration: disabling `[registration].enabled` unmounts the
  routes. No destructive migration is required.
- The stored override is nullable and inherits the baseline, so an operator who
  configures nothing sees `[registration].verification_required`.

## 8. Security review

- The public forms are the only unauthenticated write surface, fenced four
  ways: the router mounts them only under an operator-public profile *and*
  `[registration].enabled`; every handler demands the sessionless
  `eggpool_public_csrf` double-submit cookie, compared in constant time; every
  action passes `RegistrationThrottle` and answers `429` with `Retry-After`
  at capacity; and only a `selector`/`digest` pair is ever stored.
- The reserved audit actor `REGISTRATION_ACTOR` (`registration`) is not a
  user id and is never created as one; administrator actions keep their real
  actor id.
- Recovery answers identically for a known and an unknown address and cannot
  be used to verify that an address is registered.
- The SMTP password is a `SecretString`: never in SQLite, never rendered,
  never in `Debug`. `smtp_delivery` asserts the raw password never appears in
  the wire transcript, the headers, or the body.
- A `tls = "none"` submission is refused for a non-loopback host, because a
  credential on a cleartext non-loopback connection is a configuration defect
  rather than a choice.
- These paths are deliberately absent from `is_unconditionally_public`, which
  is profile-blind; the profile gate stays the only way they are reachable.

## 9. Documentation and operations

- `docs/deployment.md`: an "Email and self-registration" section covering
  enabling, the SMTP settings and the secret reference, the verification
  toggle, recovery, the base-URL requirement, edge ownership, and how to
  revert. Its "Deployment profile" table and paragraph were corrected in this
  change set: both operator-public profiles now start when their prerequisites
  hold, so the earlier "Recognised, not implemented" text was false.
- `rust/config.example.toml`: the commented `[email]` and `[registration]`
  blocks. Its `[deployment]` header and its `[email].timeout_s` comment were
  corrected in the same change set (the shipped bound is 1–60), and the runtime
  manifest was re-locked to the new digest.
- `architecture/overview.md`: the five routes in the route topology and the
  three new modules in the review index.
- `architecture/deep-dive-on-prem-user-access.md`: the registration and
  recovery subsection.
- `architecture/deep-dive-database.md`: corrected to v1–74 with a 74-entry
  checksum map and migration 72–74 sentences.
- `AGENTS.md`: module names and the unauthenticated-surface rule.
- `CHANGELOG.md`: the `Added` entries.
- `tests/tooling/test_registration_surface.py`: the surface guard.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The operator proof exercised `check-config`, the served public site, and the CSRF refusal, but not a real verify → resend → recover round trip against an SMTP listener at the process level. That sequence is covered by the target tests and by `smtp_delivery` against a loopback server. | The end-to-end mail round trip at process level rests on test-level evidence rather than a transcript. | None for closure. Capture the transcript the next time an operator instance with SMTP is available. |
| low | `check-config` reports `Registration: declared, not mounted` when a `local` configuration declares an enabled section, rather than the plan's "registration disabled". | Wording only; the fact (not mounted) is the stronger statement. | None. The line is recorded here as the actual diagnostic. |

No critical, high, or medium finding is open. No credential, token, prompt, or
raw body appears in this record.

## 11. Roadmap disposition

Milestone closed. M006 was a hard dependency of nothing except the
`public-invited` arm of the profile gate, and M007 — which consumed that arm —
is closed in the same change set. M008 stays blocked on operational
representative hardware, which is its own subject and not a dependency M006
satisfies.

## 12. Registry updates

Applied in the same commit:

- `plans/registry.md`: the milestone row moves from `ready` to `implemented`;
  the public-deployment current-state row states M001–M007 closed and M008
  blocked; the closure table gains this record; the stale sentence that "both
  operator-public profiles still fail closed with `Unimplemented`" is
  removed.
- `plans/subsystems/public-deployment-roadmap.md#12-milestone-status`: row 6
  becomes `closed` with this record's path.
- Plan header: `plans/implementation/public-deployment/006-…` moves from
  `ready` to `implemented`.

## 13. Plan corrections and deviations

- **Acceptance criterion 11 is superseded, not failed.** The plan reserved
  `public-paid` for M007 and required it to keep refusing. M007 retired
  `DeploymentProfileError::Unimplemented` in the same change set, so the
  criterion became unreachable by construction. The variant has no match in
  `rust/src`; `public-paid` refuses with a named missing prerequisite
  instead, which is the stronger fail-closed behaviour.
- **The stored verification override is not restart-required.** The plan's
  §16 handoff note said the toggle is restart-required. The shipped behaviour
  reads the stored override from the instance settings on every request, so a
  toggle applies to the next registration, while the configured baseline
  `[registration].verification_required` is restart-required. The admin page
  states exactly that.
- **`local` answers 401, not 404, on a served instance.** The route is
  unmounted, so the request reaches the authenticated router, which refuses
  before routing. The router-level test asserts 404 against an `AppState`; the
  served instance asserts 401. Both prove the path is not reachable.
- **Retention keeps a consumed pending row.** The plan's §6.2 described
  retention as deleting expired rows. Retention deletes only rows whose
  `consumed_at` is `NULL`, because the consumed row is the only durable
  address-to-member link recovery follows.
- **Operator-created-member recovery is documented, not fixed.** A member the
  operator created offline has no `pending_registrations` row, so an address
  it never supplied cannot drive recovery. The recovery section states the
  boundary instead of inventing a second link table.
- **The reload census landed at 187/64/123, not 181/64/117.** The plan
  predicted the delta correctly (13 restart-required rows) from a baseline of
  168; the tree's baseline at implementation was 169, and M007 added five more.
- **Migration numbering landed as planned.** M006 took v72 and v73, and M007
  took v74, so no re-derivation was needed.

## 14. What this milestone does not claim

This milestone does not claim deliverability qualification, bounce processing,
inbound mail, HTML templates, or any provider-specific SMTP behaviour. It does
not claim an anti-bot mechanism beyond the bounded per-peer budget and the
double-submit token, and it does not claim email as a sign-in identity: the
username remains the identity and the address is a verified attribute. It does
not claim any change to `local`, to the administrator's creation or reset
path, or to the credential model, and it does not claim the paid profile —
`public-paid` is M007's, and this record neither qualifies nor widens it.
