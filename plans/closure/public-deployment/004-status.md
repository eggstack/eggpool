# Public Deployment Milestone 004 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/004-upstream-redistribution-attestation-and-profile-eligibility.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#12-milestone-status`

Repository baseline reviewed: `3ac4f8b8bc77f1907418eafa52209cce2abc3394`

Implementation commits or pull requests:

- No commit. The change set is uncommitted on branch
  `feat/routing-exposure-provider-family-correction`, created from `3ac4f8b8`.
  It shares a worktree with the Routing Policy M005 and Request Admission M010
  change sets, which are separate and untouched by this record.

## 1. Executive finding

"May this upstream be redistributed" is now an explicit per-account operator
attestation, and an operator-public profile enforces it. `redistribution_approved`
is absent by default, so absence means *not approved*, and it is inert under
`local`. Under an operator-public profile a configuration with no enabled
attested account is refused with a message that names the profile and the exact
configuration path, and a configuration that does have one is still refused for
the existing, unchanged reason. Selection excludes an unattested account with
the stable reason code `redistribution_unattested` before any candidate is
built, and the exclusion is an authorization decision rather than a health
signal: the registry, the health gate, the quota projection, and `/accounts`
still describe every configured account.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The attestation is a configuration fact that defaults closed | `rust/tests/account_attestation.rs::an_absent_attestation_key_means_not_approved`, `an_explicit_attestation_key_parses`, `a_misspelled_attestation_key_is_rejected` | pass | Absent is false; a misspelling is refused by `deny_unknown_fields` |
| An operator-public profile declares the prerequisite | `rust/tests/account_attestation.rs::an_operator_public_profile_without_attestation_names_the_missing_prerequisite` | pass | The message names the profile and `redistribution_approved = true` under `[[providers.<id>.accounts]]` |
| An attested account does not satisfy the prerequisite by itself | `rust/tests/account_attestation.rs::an_attested_but_disabled_account_does_not_satisfy_the_prerequisite` | pass | A disabled account never counts |
| The precedence is unknown, then local, then prerequisite, then unimplemented | `rust/tests/account_attestation.rs::the_precedence_is_unknown_then_local_then_prerequisite_then_unimplemented`; `rust/src/deployment.rs` unit tests | pass | Both refusal arms are reachable and tested |
| The profile validator has one implementation | `rust/src/deployment.rs::resolve`; `tests/tooling/test_deployment_profile_vocabulary.py::test_every_load_path_resolves_through_the_owner` | pass | Load, `check-config`, and generation construction all call it |
| Routing identity carries the attestation | `rust/tests/account_attestation.rs::the_registry_carries_the_attestation_from_the_configuration_snapshot` | pass | The flag travels through the one registry constructor, so the durable path carries it too |
| An unattested account is never offered under a public policy | `rust/tests/account_attestation.rs::an_operator_public_policy_never_offers_an_unattested_candidate` | pass | Only the attested candidate is eligible; the reason code is `redistribution_unattested` |
| `local` is unaffected | `rust/tests/account_attestation.rs::a_local_policy_ignores_the_attestation_entirely` | pass | The two candidate plans are byte-for-byte identical |
| The reload classification pins the leaf | `rust/tests/runtime_lifecycle_r005.rs::the_redistribution_attestation_requires_a_restart` | pass | The leaf is `RestartRequired`; every other account leaf stays `Live`; the census is unchanged at 160/64/96 |
| The operator can see the attestation | `rust/tests/on_prem_admin_ui.rs::the_accounts_page_shows_the_redistribution_attestation_state`; `rust/tests/deployment_profile.rs::check_config_reports_the_attested_account_count` | pass | An `Attested` cell on `/accounts` and a count line in `check-config` |
| No diagnostic carries a credential | `rust/tests/account_attestation.rs::a_refusal_never_echoes_a_credential_or_an_account_name` | pass | A sentinel credential never reaches a diagnostic |

## 3. Production implementation evidence

- `rust/src/config.rs`: `AccountConfig.redistribution_approved` with a
  `false` default, added to the hand-written secret-redacting `Debug`.
- `rust/src/deployment.rs`: `resolve(value, config)`,
  `check_prerequisites(self, config)`, the `MissingPrerequisite` variant,
  and `attested_account_count(config)`. The precedence is documented in the
  function comment and asserted as a table.
- `rust/src/accounts/registry.rs`: `AccountIdentity.redistribution_approved`,
  populated from the configuration snapshot in the one constructor.
- `rust/src/routing/eligibility.rs`: `EligibilityPolicy.require_redistribution_approval`
  and the exclusion, ahead of the personal-binding check.
- `rust/src/config_reload_policy.rs`: a suffix rule inside `disposition_for`
  that classifies a path under `accounts.` ending in
  `.redistribution_approved` as `RestartRequired`, ahead of the `accounts.`
  prefix arm.
- `rust/src/runtime.rs`: `check-config` prints
  `Attested accounts: {attested} of {enabled}`.
- `rust/src/server/dashboard/render/accounts.rs` and
  `rust/src/server/dashboard/routes.rs`: the `Attested` cell and the
  config-derived attested set.
- `rust/config.example.toml`: the commented key; the runtime manifest is
  re-locked.

## 4. Verification executed

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --test account_attestation --test deployment_profile --test runtime_lifecycle_r005 --test on_prem_admin_ui --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

Results on macOS arm64, all local (no CI run):

- `account_attestation`: 13 passed. `deployment_profile`: 12 passed.
  `runtime_lifecycle_r005`: 14 passed. `on_prem_admin_ui`: 16 passed.
  `build_manifest`: 4 passed.
- The full serial workspace suite reports 101 `test result: ok` lines and 1387
  passed tests with zero failures, and the tooling suite reports 297 passed and
  1 skipped.

## 5. Defects found during verification and fixed

- The ad-hoc mutation SQL was source-blind once the reload census gained a
  non-`Live` account leaf. `set_rule` now names its conflict target
  explicitly and the ad-hoc removal is scoped to `source = 'adhoc'`, so an
  ad-hoc removal can never delete a plan-sourced rule.

## 6. Plan corrections and re-pointed M001 assertions

The M001 assertion `operator_public_profiles_fail_closed_naming_the_profile`
expected the message to say "not implemented" for an unattested fixture. Under
M004 that fixture is refused earlier, with the actionable prerequisite message.
The assertion was re-pointed to assert that the profile is named and that the
value is not an unknown profile, and two new assertions carry the closed
behaviour: `an_unattested_operator_public_profile_names_the_missing_prerequisite`
and `an_attested_operator_public_profile_still_fails_closed_as_unimplemented`.
The closed M001 behaviour is therefore preserved and still evidenced: an
operator-public profile never starts.

One further deviation from the plan text: `Config::deployment_profile()` now
parses the configured value instead of resolving it, so "which profile is
configured" and "may the instance start under it" are two distinct questions.
That is the behaviour the M001 closure record already described ("parses-or-local
as the closed fallback for an unvalidated value"), and it is what lets a
selection policy reason about an operator-public posture before a later
milestone makes such an instance startable. No operator-public instance can
start in this release, so the observable behaviour is unchanged.

## 7. What this milestone does not claim

This milestone does **not** claim that a running public instance refuses
unattested traffic end to end. No operator-public profile can start in this
release, because the not-implemented arm of the precedence list is still in
place, so the end-to-end claim belongs to the milestone that first makes an
operator-public profile startable. What this milestone does claim is the two
observable outcomes it was scoped for: the refusal is now specific and
actionable, and the selection predicate is implemented and unit-tested as pure
code, so the day the not-implemented arm is removed the enforcement is already
correct and already covered.

## 8. Documentation and operator evidence

- `docs/deployment.md`: the attestation prerequisite, the exact key, what the
  refusal says, and that `local` ignores the key.
- `architecture/deep-dive-routing.md`: the `redistribution_unattested` reason
  code, the policy flag, and the rule that authorization exclusions precede
  scoring.
- `AGENTS.md`: the rule that an `accounts.*` leaf carrying an authorization
  fact must pin a suffix rule inside `disposition_for`.
- `CHANGELOG.md`: one `Added` entry.
- `tests/tooling/test_deployment_profile_vocabulary.py`: three new guards for
  the attestation default, the non-`Live` disposition, and the suffix rule
  living inside the single authority.
