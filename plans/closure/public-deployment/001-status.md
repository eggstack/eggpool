# Public Deployment Milestone 001 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/001-deployment-profile-selection-and-fail-closed-prerequisites.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#12-milestone-status`

Repository baseline reviewed: `3ac4f8b8bc77f1907418eafa52209cce2abc3394`

Implementation commits or pull requests:

- No commit. The change set is uncommitted on branch
  `feat/routing-exposure-provider-family-correction`, created from `3ac4f8b8`.
  It shares a worktree with the Routing Policy M005 and Request Admission M010
  change sets, which are separate and untouched by this record.

## 1. Executive finding

A deployment can now state what it serves, and a public claim is refused instead
of being silently downgraded or silently honoured. `[deployment].profile`
accepts exactly `local`, `public-invited`, and `public-paid`; `local` is the
default and changes nothing, and both operator-public values fail closed as
"not implemented in this release" at configuration load and again when a
runtime generation is built. No public route, credential, or capability ships
with this milestone, which is the point: the profile is the gate the later
public milestones attach to.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One profile vocabulary | `rust/src/deployment.rs`; `tests/tooling/test_deployment_profile_vocabulary.py::test_profile_vocabulary_is_the_documented_set` | pass | Exactly `local`, `public-invited`, `public-paid` |
| Profile literals have one owner | same guard, `test_profile_literals_have_one_owner` | pass | No operator-public literal outside `deployment.rs`, doc comments included |
| `local` stays the default | `rust/tests/deployment_profile.rs::absent_section_resolves_to_local`, `explicit_local_resolves` | pass | Manual `Default` on `DeploymentConfig` |
| Operator-public profiles fail closed | `rust/tests/deployment_profile.rs::public_invited_is_rejected`, `public_paid_is_rejected` | pass | Each message names the profile and says it is not implemented |
| Unknown values fail closed and list the set | `rust/tests/deployment_profile.rs::unknown_profile_is_rejected_and_lists_accepted_values` | pass | All three accepted values appear in the message |
| Every load path resolves the profile | same guard, `test_every_load_path_resolves_through_the_owner` | pass | `Config::validate` once, generation construction once |
| The CLI refuses a public profile before serving | `rust/tests/deployment_profile.rs::check_config_reports_local`, `check_config_rejects_public_invited`, `check_config_rejects_public_paid` | pass | Spawns `env!("CARGO_BIN_EXE_eggpool")`; non-zero exit and stderr |
| Profile changes are restart-required | `rust/tests/runtime_lifecycle_r005.rs::deployment_profile_changes_require_a_restart`; same guard, `test_profile_changes_require_a_restart` | pass | Explicit census row, not the `RestartRequired` default |
| The resolved profile is visible | `cargo run -- check-config` detail output in the three `deployment_profile` tests | pass | First detail line is `Deployment profile: local` |
| Compatibility projection stays complete | `rust/tests/runtime_lifecycle_r005.rs::exact_r001_field_dispositions_are_ported`, `serialized_schema_projection_is_the_coverage_guard` | pass | Totals rise to 160 dispositions, 64 live, 96 restart-required |
| No public capability ships | `rust/src/deployment.rs::check_prerequisites`; full serial suite | pass | Every operator-public profile returns `Unimplemented` |

## 3. Production implementation evidence

- `rust/src/deployment.rs` (new): `DeploymentProfile` with `ALL`,
  `as_str`, `parse`, `accepted_values`, `is_operator_public`, and a private
  `check_prerequisites` that returns `Unimplemented` for both public profiles.
  Diagnostics echo at most 64 bytes of the rejected value.
- `rust/src/config.rs`: `DeploymentConfig { profile: String }` is the first
  `Config` field, `Config::validate` resolves it as its first statement, and
  `Config::deployment_profile()` parses-or-`Local` as the closed fallback for
  an unvalidated value.
- `rust/src/runtime_lifecycle/generation.rs`: `RuntimeGeneration` carries the
  resolved profile, re-checks it in `new` and `from_inference`, and exposes it
  through `deployment_profile()`.
- `rust/src/config_reload_policy.rs`: `deployment.profile` is classified
  `RestartRequired` with an explicit entry.
- `rust/src/runtime.rs`: `check-config` prints the resolved profile.
- `rust/config.example.toml`: an active `[deployment]` section with
  `profile = "local"`; `rust/assets/runtime-manifest.json` is re-locked.

## 4. Verification executed

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test deployment_profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r005 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Results on macOS arm64, all local (no CI run):

- `deployment_profile`: 7 passed. `runtime_lifecycle_r005`: 13 passed.
  `build_manifest`: 4 passed.
- The full serial workspace suite reports 98 `test result: ok` lines and zero
  failures; the no-default-features `check` and `clippy` gates pass.
- Tooling: ruff format and check pass, pyright passes, and the tooling suite
  reports 283 passed with 1 skipped. `validate_release_docs.py` reports
  `pass` for 7 documents.

## 5. Reviews

- **Invariant review.** `local` remains the default and the closed posture, so
  an installation that never sets a profile behaves exactly as before. An
  unknown value can never widen exposure: it is rejected at load, and the
  parse-or-`Local` fallback only applies to a value that never passed
  validation. No invariant in roadmap §2 regressed; the change is additive.
- **Security review.** No credential, key, or secret enters the profile path.
  Diagnostics name the rejected value for at most 64 bytes and never echo
  configuration content. The refusal is not a warning: `check-config` exits
  non-zero and `serve` fails to build a generation.
- **Migration review.** No migration. The schema census stays at the highest
  existing migration, and `build_manifest` still verifies the manifest.
- **Failure review.** Both public profiles fail closed rather than degrading to
  `local`, and the failure is visible in `check-config` before a server start.

## 6. Documentation and operator evidence

- `docs/deployment.md`: a "Deployment profile" section states the default, the
  two recognised-but-unimplemented profiles, the double validation, the
  restart-required classification, and the `check-config` detail line.
- `rust/config.example.toml`: the active section is the operator-visible
  example, re-locked in `rust/assets/runtime-manifest.json`.
- `architecture/overview.md` and `AGENTS.md`: the migration census and the
  module layout name the new module.
- `CHANGELOG.md`: one entry under "Added".

## 7. Unresolved findings

None at any severity. The milestone deliberately ships no public capability, so
there is no operational prerequisite to leave open; the public profiles are the
attachment point for M004, M005, and M008.

## 8. Disposition

**closed.**

## 9. Registry updates

- `plans/registry.md`: the public-deployment roadmap moves to `active`
  (M001 and M002 closed, M003–M008 not started), both ready rows are removed,
  and this closure is registered under "Recently closed".
- `plans/subsystems/public-deployment-roadmap.md`: status moves to `active`;
  milestone 1 is `closed` with this record linked, and the milestones that
  M001's closure unblocks are recorded as unblocked with no implementation plan
  yet.
- `plans/implementation/public-deployment/001-...`: status `implemented`.
