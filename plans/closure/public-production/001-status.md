# Public Production Milestone 001 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/001-retire-upstream-redistribution-attestation.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-1--retire-upstream-redistribution-attestation`

Repository baseline reviewed: `adaacbbb` (the planning baseline; the plan was written
against `6f0b158c`)

Implementation commits or pull requests:

- `9f7cf26e` — retire the upstream redistribution attestation from the public
  profiles: the tolerant `AccountConfig` field, the factual enabled-account
  prerequisite, the runtime retired-key notice and `check-config` lines, the
  dashboard column removal, the rewritten `account_attestation` suite, the
  focused test updates, the operator documents, the configuration template, and
  the tooling guard.
- `3652d028` — correct the configuration-template digest in the pinned runtime
  manifest and the retired-key guard's whitespace folding that the full
  verification run found; this is the only change between `9f7cf26e` and the
  verified tree.

## 1. Executive finding

Milestone 001 is closed. The unverifiable upstream redistribution attestation is
gone from the public profiles: an upstream account carries no legal-attestation
fact, no selection predicate reads one, and the dashboard renders no attested
column. Both operator-public profiles now refuse to start only when no upstream
account is enabled, naming that factual requirement, and upstream terms
compliance is the operator's responsibility rather than a code claim.

The retired key `providers.<id>.accounts.redistribution_approved` is tolerated
for one release, in the same way as the earlier retired
`database.worker_threads` key: the 0.9.0 loader accepts the key, ignores its
value, never reads it, and reports the key and the 0.9.1 release in which the key
stops being accepted. The key is not part of the serialized `AccountConfig`
shape and is excluded from its `Debug` output.

No request-path permission changed. The routing and admission decisions that
read eligibility now see an account without the removed predicate; a disabled
account remains excluded as `disabled`. No new attestation, configuration leaf,
migration, route, public figure, or provider credential handling was added.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The retired attestation is removed from `AccountConfig` and its serialized shape | `rust/src/config.rs` — `RETIRED_REDISTRIBUTION_APPROVED_KEY`, `RETIRED_REDISTRIBUTION_APPROVED_LAST_ACCEPTED_RELEASE`, `AccountConfig` with `#[serde(skip_serializing, rename = "redistribution_approved")]` and `retired_redistribution_approved: Option<bool>` | pass | The field is a tolerant `Option<bool>`, defaults to `None`, is never read, and is excluded from `Debug`; a malformed non-boolean value and a misspelled key are rejected by the loader. |
| The loader accepts the key for the 0.9.0 release, ignores its value, and states the 0.9.1 release in which it stops being accepted | `rust/src/runtime.rs` — `retired_configuration_notice`, `retired_configuration_check_line`; `rust/tests/account_attestation.rs` retirement cases | pass | One bounded notice covers both retired keys, names only the key and the release, reads no value, and appears once at startup and on `check-config`. |
| The operator-public prerequisite is at least one enabled upstream account | `rust/src/deployment.rs` — `enabled_account_count`, `ENABLED_ACCOUNT_PREREQUISITE`; `public-invited` and `public-paid` prerequisite arms | pass | A disabled account is not counted; the refusal names the enabled-account configuration shape, and the disabled account remains excluded as `disabled`. |
| No selection predicate reads an attestation and no eligibility reason remains | `rust/src/routing/eligibility.rs`; `rust/src/accounts/registry.rs` | pass | `require_redistribution_approval` and `redistribution_unattested` are absent; `AccountIdentity` carries no attestation field. |
| The reload policy carries no retired-key row | `rust/src/config_reload_policy.rs`; `tests/tooling/test_deployment_profile_vocabulary.py` | pass | `redistribution_approved` is absent from the policy, `FIELD_DISPOSITIONS` remains the only exact-path table, and the accounts prefix arm stays `Live`. |
| `eggpool check-config` reports enabled accounts and the retired keys | `rust/src/runtime.rs` `check_config`; `rust/tests/deployment_profile.rs` | pass | The output carries `Enabled accounts: 1 of 1`, `Retired keys: providers.<id>.accounts.redistribution_approved`, the `0.9.1` release, and `Retired keys: none` for a clean file. |
| The operator dashboard renders no attested column | `rust/src/server/dashboard/routes.rs`, `render/mod.rs`, `render/accounts.rs`; `rust/tests/on_prem_admin_ui.rs` | pass | The `Attested` column and its plumbing are removed; the page renders both accounts and asserts no `>Attested</th>`. |
| The operator documents describe operator responsibility and the retirement | `docs/deployment.md`, `architecture/deep-dive-routing.md`, `rust/config.example.toml` | pass | The template documents the enabled-account prerequisite and no retired key; the routing deep dive no longer carries the attestation predicate. |
| Focused suites and the tooling guard cover the retirement | `rust/tests/account_attestation.rs`; `tests/tooling/test_deployment_profile_vocabulary.py` | pass | The 14-test suite covers absent, ignored, unserialized, malformed, misspelled, enabled-account, precedence, registry, public-policy, disabled-exclusion, and personal-upstream regressions; the guard pins the retirement and tolerance. |
| A personal upstream install remains unaffected | `rust/tests/account_attestation.rs`; `install_personal_account_files`, `CredentialStore::from_config_near`, `personal_env_path` | pass | The installed account is enabled without an attestation, a missing credential still fails closed, and rollback restores the file. |

## 3. Production implementation evidence

- `rust/src/config.rs`: the two retired-key constants and the tolerant
  `retired_redistribution_approved: Option<bool>` field with serde
  `skip_serializing` and the rename to the retired key.
- `rust/src/deployment.rs`: `enabled_account_count` counts enabled accounts
  only; `ENABLED_ACCOUNT_PREREQUISITE` is the factual prerequisite both
  operator-public profiles use; the attestation constant and count are removed.
- `rust/src/runtime.rs`: `retired_configuration_notice` and
  `retired_configuration_check_line` cover both retired keys and name the
  0.9.1 release; `check_config` prints `Enabled accounts: {enabled} of {total}`.
- `rust/src/routing/eligibility.rs` and `rust/src/accounts/registry.rs`: the
  attestation predicate, exclusion reason, and identity field are removed.
- `rust/src/config_reload_policy.rs`: the retired-key suffix rule is removed.
- `rust/src/server/dashboard/routes.rs`, `render/mod.rs`,
  `render/accounts.rs`: the `attested_accounts` set and `Attested` column are
  removed.
- Tests: `rust/tests/account_attestation.rs` (14 tests),
  `rust/tests/deployment_profile.rs` (16 tests), and the focused edits in
  `public_registration.rs`, `public_member_surface.rs`, `server_transport.rs`,
  `billing_settlement.rs`, `public_site_models.rs`,
  `on_prem_admin_ui.rs`, and `runtime_lifecycle_r005.rs`.
- `tests/tooling/test_deployment_profile_vocabulary.py`: the three attestation
  guards became retirement, tolerance, enabled-account-count, and dashboard-column
  guards; its constant assertions fold source whitespace.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
git diff --check
```

Focused suites run before the final full pass:

```bash
cargo test --manifest-path rust/Cargo.toml --test account_attestation -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib deployment:: -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib runtime::tests::the_retired -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test deployment_profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
uv run pytest tests/tooling/test_deployment_profile_vocabulary.py -q --tb=short
```

### Results

The first full run found two verification defects, both repaired in `3652d028`
and re-run before this record was written: `rust/assets/runtime-manifest.json`
still held the pre-change configuration-template digest
(`tests/build_manifest.rs::rust_owned_runtime_assets_are_complete_and_hash_locked`
failed with `runtime asset drift: rust/config.example.toml`), and the
retired-key guard in `tests/tooling/test_deployment_profile_vocabulary.py`
expected two constant definitions on single lines where the formatter splits them.

On the verified tree (`3652d028`), all commands exited 0:

- Formatting, strict Clippy, no-default check, and no-default strict Clippy are
  clean.
- The serial workspace suite passed: 128 test binaries reported
  `test result: ok`, 2,108 passed, 0 failed, 2 ignored (both pre-existing
  environment-gated qualifications).
- The tooling suite passed: 593 passed, 1 skipped, in 119.64 s.
- Ruff format reports 118 files already formatted, Ruff check reports all checks
  passed, Pyright reports 0 errors and 0 warnings, the release-document
  validator reports `status: pass` over 7 documents, and `git diff --check` is
  clean.
- Focused results: `account_attestation` 14 passed; `deployment::` 33 passed;
  `runtime::tests::the_retired` 3 passed; `deployment_profile` 16 passed;
  `build_manifest` 4 passed; the vocabulary guard file 13 passed.

No live operator-public request was exercised in this milestone's verification;
the profile behavior is covered by the deployment-profile and account-attestation
targets, and no runtime behavior claim beyond them is made.

## 5. Invariant review

- A `local` instance is unchanged: the removed predicate was inert under
  `local` and no admission, routing, budget, or response decision changed.
- One factual prerequisite per operator-public profile: both `public-invited`
  and `public-paid` reach the same enabled-account check and fail closed on a
  configuration with no enabled account.
- No selection bypass: a disabled account stays excluded as `disabled`, and a
  disabled account is never counted toward the prerequisite.
- No secret or diagnostic leak: the retirement notice names only a configuration
  key and a release, and no account credential, URL, or environment value
  appears in the notice, the dashboard, or the refusal.
- The single SQLite connection/gate/worker, runtime flavour, transport ceilings,
  streaming bridge, and routing selection lock are untouched.
- No schema migration, no configuration leaf, no public route, and no public
  figure changed.

## 6. Failure and recovery review

- Loading a file with the retired key is deterministic: the value is ignored,
  the account remains whatever its enabled state says, and the startup notice
  and `check-config` line report the key and the 0.9.1 release.
- A malformed retired value (non-boolean) is rejected by the existing TOML
  loader rather than coerced; a misspelled key is rejected by
  `deny_unknown_fields`.
- A reload that changes only the retired key is classified by the existing
  policy with no row: the key is not a supported leaf, so it follows the
  existing unsupported-key behavior.
- Restart loses nothing: the retired key is not stored state and has no default.
- No new work, lock, task, or resource was added, so there is no contention or
  cancellation surface in this milestone.

## 7. Migration and compatibility review

No migration, no schema change, and no stored state. The retired key is
tolerated for 0.9.0 and rejected from 0.9.1, and the instance names the key and
the 0.9.1 release once at startup and on `eggpool check-config`. Existing
configuration files without the key load identically and produce no notice. The
public profile prerequisite remains factual, so an existing operator-public
instance with at least one enabled account keeps starting, while an instance with
none is refused naming the enabled-account configuration shape. Rollback is the
reverse code change; the database file is not touched.

## 8. Security review

- Authentication and authorization are unchanged. No route, principal kind, or
  scope reads the removed field.
- The retirement notice and `check-config` line are secret-free: they name a
  configuration key and the 0.9.1 release and never read or echo the ignored
  value.
- No new input surface: the retired key is parsed as a boolean under the existing
  `deny_unknown_fields` loader and never reaches a decision.
- No audit behavior changed: the milestone writes no new audit row.
- No denial-of-service or enumeration surface was added; the README, template,
  and documents were reviewed for secrets and none was added.

## 9. Documentation and operations

- `docs/deployment.md` replaces the attestation section with “Upstream accounts
  and operator responsibility”, the enabled-account refusal, and the retired-key
  notice under 0.9.0/0.9.1.
- `architecture/deep-dive-routing.md` removes the attestation predicate and the
  `redistribution_unattested` reason.
- `rust/config.example.toml` removes the retired key and states the
  operator-responsibility comment; its pinned manifest digest is updated.
- `AGENTS.md` records the retirement and the factual prerequisite.
- Guards: `tests/tooling/test_deployment_profile_vocabulary.py` pins the retired
  key, the tolerance release, the enabled-account prerequisite, the absence of
  the reload row, and the absence of the dashboard column.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The startup notice and the refusal line were verified through unit tests, `deployment_profile`, and `check-config` output, not through a live operator-public `serve` run | The rendering path and the notice are covered by `runtime::tests::the_retired` unit tests and the `check-config` output; no live startup capture was recorded | None required for this milestone; a later operator-surface milestone that touches startup diagnostics may capture it live |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 001 is closed, and the next dependency may proceed. Its exit conditions
are met: the retired field is out of the live and serialized shape, the tolerant
key is accepted with a notice naming 0.9.1, both operator-public profiles depend
on at least one enabled account, the dashboard and selection predicate no longer
read an attestation, and the focused and full verification gates pass.

The hard dependency that blocked `public-production` M002 — proposed ADR-0042
acceptance — is satisfied by the planning baseline. The registry's blocked-work
row for M002 is promoted to ready in the same commit as this record.
`public-production` M008, `public-production` M010, `public-production` M011,
and `public-production` M012 remain ready as recorded.

## 12. Registry updates

Applied in the same commit as this record:
`plans/registry.md` moves the public-production subsystem row to `active`
with M001 recorded closed and the three ADRs recorded accepted, removes the
public-production M001 row from the blocked-work table, and adds the M001 row to
the recently-closed table; `plans/implementation/public-production/001-retire-upstream-redistribution-attestation.md`
moves its status from `in progress` to `implemented`;
`plans/subsystems/public-production-roadmap.md` moves the M001 row to
`closed` with this record's path and clears its blocker.
