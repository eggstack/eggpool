# Deployment Capacity Milestone 001 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/001-capacity-posture-and-public-prerequisites.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-1--capacity-posture-vocabulary-public-prerequisites-and-diagnostics`

Repository baseline reviewed: `14d526cc` on branch
`feat/routing-exposure-provider-family-correction`. The plan's stated baseline
`5d78693a` is its ancestor; `14d526cc` added the roadmap, the three
implementation plans, and the registry rows, and changed no runtime code.

Implementation commits or pull requests:

- `42d04ed3` — the implementation commit for M001: the capacity
  posture vocabulary and its single resolver in `rust/src/deployment.rs`, the
  `[deployment].capacity` leaf and its validation in `rust/src/config.rs`, the
  restart-required reload row in `rust/src/config_reload_policy.rs`, the
  `check-config` line and the inherited-posture startup notice in
  `rust/src/runtime.rs`, the generation-time re-check in
  `rust/src/runtime_lifecycle/generation.rs`, the operator template and its
  pinned runtime-asset hash, the operator documentation, the new
  `rust/tests/capacity_posture.rs` target, the inherited-posture assertion
  in `rust/tests/deployment_profile.rs`, the pinned reload-policy counts,
  the restart-classification oracle row, and the tooling guards.
- The commit that carries this record also carries the implementation plan's
  status change, the roadmap row, and the registry rows.

The `legacy_unmigrated` access state and the `artifacts/eggpool-eggfetch-030`
submodule are untouched by this change set.

## 1. Executive finding

Milestone 001 is closed. The instance now states its intended capacity in one
three-valued leaf beside the deployment profile, and a declared public
posture is refused at load unless the facts it depends on are declared.

The posture is an axis, not a permission. `[deployment].capacity` accepts
`inherit`, `local`, and `public`; `inherit` is the default and derives the
posture from the deployment profile without running any capacity check, so
an existing `public-invited` or `public-paid` instance keeps starting
exactly as it does today. Only an explicitly declared posture is checked.

The milestone changed no request-path decision. No default, pool size,
timeout, admission outcome, or response status moved. The deferred work the
roadmap records for M004 — a code-owned admission default applied to a
declared public posture — is not implemented here, and no posture-dependent
default was added in its place.

One deliberate deviation from the plan is recorded here. The plan wrote that
each refusal reuses `DeploymentProfileError::MissingPrerequisite`. That
variant renders `deployment profile {profile:?} requires {prerequisite}`, so
reusing it for a capacity refusal produced `deployment profile "public"
requires ...` and sent the operator to a profile that was never at fault.
Two capacity-specific variants were added instead,
`MissingCapacityPrerequisite` and `UnknownCapacity`, so a refusal reads
`capacity posture "public" requires ...`. The deployment-profile variants
are byte-identical to their baseline, so every existing profile refusal and
every closure record that quotes one still holds.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|---|
| `[deployment].capacity` accepts exactly `inherit`, `local`, `public` | rust/src/deployment.rs:23 | pass | `CapacityPosture::ALL` carries the two resolved postures and `capacity_inherit_value` carries the third declaration; `CapacityPosture::parse("inherit")` is `None` because the inherited marker is not a posture. |
| `inherit` and `local` produce byte-identical runtime behavior to baseline | rust/src/deployment.rs:771 | pass | `inherit` never reaches the prerequisite set, and an explicit `local` posture resolves without one. The inherited posture is a diagnostic fact only: no request path reads it in this milestone. |
| A declared public posture with default provider pools refuses to start, naming `providers.<id>.max_connections` and the shortfall | rust/src/deployment.rs:807 | pass | One enabled account at the default 32 connections is 32, below the required 64, and the refusal names `providers.<id>.max_connections (at least 64 enabled-account connections required)`. |
| A declared public posture with a `pool_timeout_s` above 10 seconds refuses, naming `providers.<id>.pool_timeout_s` | rust/src/deployment.rs:829 | pass | The check applies to enabled providers only: a provider whose accounts are all disabled is skipped, and the unit test proves that a disabled provider with an excessive wait does not refuse. |
| A declared public posture with no admission rate refuses, naming both accepted keys | rust/src/deployment.rs:870 | pass | The refusal names `[admission_fairness].requests_per_minute_per_principal` and `[admission_fairness].global_requests_per_minute`, and either one alone satisfies it. |
| `eggpool check-config` states the posture and whether it was declared | rust/src/runtime.rs:3155 | pass | The captured output for the three values is `Capacity posture: local (inherited)`, `Capacity posture: local (declared)`, and `Capacity posture: public (declared)`. |
| One module owns the vocabulary; a repository-text test proves no second module matches the literals | tests/tooling/test_deployment_profile_vocabulary.py:151 | pass | The guard pins the set of `rust/src` files that mention the capacity vocabulary to exactly `config.rs`, `config_reload_policy.rs`, `deployment.rs`, and `runtime.rs` — the owner and its three callers. |
| A reload that would leave a declared public posture short of its fan-in is refused rather than published | rust/src/config.rs:2701 | pass | `Config::from_toml_bytes` calls `config.validate()`, and `validate` resolves the capacity posture, so a candidate whose providers fall below the fan-in is refused at load. `providers.*` is `Live` and the posture is `RestartRequired`, so the two compose safely. |
| An operator-public instance with no capacity leaf still starts and serves a request | rust/tests/deployment_profile.rs:489 | pass | The existing operator-public target now also asserts that the inherited capacity resolves to `Public`/`Inherited` on a live instance, and its request assertion is unchanged. |
| The posture is restart-required | rust/src/config_reload_policy.rs:631 | pass | The row sits beside the profile row, and the unit test proves `classify_transition` reports `RestartRequired` for a capacity-only change. |

## 3. Production implementation evidence

- The vocabulary: `rust/src/deployment.rs:23` declares `CapacityPosture`
  (`Local`, `Public`) with `ALL`, `as_str`, `parse`, and `accepted_values`;
  `rust/src/deployment.rs:55` declares `CapacityDeclaration` (`Inherited`,
  `Declared`); `rust/src/deployment.rs:72` declares `ResolvedCapacity`,
  carrying the posture and the declaration as two separate facts.
- The single resolver: `rust/src/deployment.rs:342` (`resolve_capacity`) is the
  only function that reads the leaf. `inherit` derives the posture from the
  profile and returns `Inherited` without a check; an explicit value returns
  `Declared` and reaches the prerequisite set.
- The prerequisite set: `rust/src/deployment.rs:375`
  (`check_capacity_prerequisites`) enforces the three facts — a fan-in of at
  least `PUBLIC_MIN_UPSTREAM_FAN_IN` (64) connections on one enabled
  provider, `PUBLIC_MAX_POOL_TIMEOUT_S` (10.0 seconds) on every enabled
  provider, and at least one positive declared admission rate. The three
  refusal texts are the constants at `rust/src/deployment.rs:262`,
  `rust/src/deployment.rs:264`, and `rust/src/deployment.rs:266`.
- The truthful refusal: `rust/src/deployment.rs:301`
  (`MissingCapacityPrerequisite`) and `rust/src/deployment.rs:307`
  (`UnknownCapacity`) render the posture. The deployment-profile variants
  above them are unchanged.
- The configuration leaf: `rust/src/config.rs:185` adds
  `DeploymentConfig::capacity` with a documented `"inherit"` default;
  `rust/src/config.rs:2589` adds the deterministic, I/O-free accessor
  `Config::capacity`; `rust/src/config.rs:2717` calls the resolver from
  `Config::validate`, so the value cannot load in one path and be refused in
  another.
- The reload classification: `rust/src/config_reload_policy.rs:631` adds
  `("deployment.capacity", ReloadDisposition::RestartRequired)` beside the
  profile row.
- The operator surfaces: `rust/src/runtime.rs:3155` prints the posture line in
  `check-config`; `rust/src/runtime.rs:3065`
  (`warn_inherited_capacity_posture`) emits one bounded stderr notice when the
  profile is operator-public and the posture is inherited, and
  `rust/src/runtime.rs:3047` decides that case from the deployment
  vocabulary only.
- The generation boundary: `rust/src/runtime_lifecycle/generation.rs:671`
  resolves the capacity posture through the same accessor before any
  candidate resource exists, so a direct Rust caller cannot publish a
  generation whose declared posture was never checked.
- The template: `rust/config.example.toml` documents the leaf, the three
  values, and the prerequisite set. The template is a pinned runtime asset,
  so `rust/assets/runtime-manifest.json` carries its new hash.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test deployment_profile -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

The workspace run exited 0. Its 125 test binaries reported `test result: ok`;
the `eggpool` library target alone reported 549 passed and 0 failed, and the
whole workspace reported 1,945 passed with 0 failed and 2 ignored. No target
reported a failure, a panic, or an error, and the run used `--no-fail-fast`
so one target's failure could not hide another's. The two ignored tests are
pre-existing, environment-gated qualifications - a manual file-backed dashboard
time-to-first-token query-plan run and a live Ollama embedding run - and
neither is in this milestone's scope.

Formatting clean; strict Clippy clean on the default and the no-default
feature sets; the no-default check clean. The serial Rust suite passed
1,945 tests with 0 failed and 2 ignored across 125 suites. The focused
targets passed — `capacity_posture` 8 and `deployment_profile` 16, with 0
failed each. The tooling suite passed 534 tests with 1 skipped; the
release-docs validation reported `status: pass` over 7 documents; Ruff
reported 0 errors and 111 files already formatted; Pyright reported 0 errors
and 0 warnings over `scripts/`; and the whitespace check was clean.

All of these results were produced on the milestone's own change set with no
other milestone's work present in the tree.

### The operator-visible refusals, captured

Against the built binary, on configurations that differ only in the capacity
leaf and the three facts it depends on:

```text
===== inherit (absent leaf) (exit 0) =====
  Capacity posture: local (inherited)

===== local (declared) (exit 0) =====
  Capacity posture: local (declared)

===== public (declared, satisfied) (exit 0) =====
  Capacity posture: public (declared)

===== public - short fan-in (exit 1) =====
Configuration validation failed: capacity posture "public" requires providers.<id>.max_connections (at least 64 enabled-account connections required)

===== public - slow pool wait (exit 1) =====
Configuration validation failed: capacity posture "public" requires providers.<id>.pool_timeout_s (maximum 10.0 seconds)

===== public - no admission rate (exit 1) =====
Configuration validation failed: capacity posture "public" requires either
`[admission_fairness].requests_per_minute_per_principal > 0` or
`[admission_fairness].global_requests_per_minute > 0`

===== unknown value (exit 1) =====
Configuration validation failed: unknown capacity posture "datacenter"; accepted values are inherit, local, public
```

Every refusal names a configuration key and a threshold. No refusal names an
account, a credential, an upstream URL, or an environment value.

### What was not verified

The startup notice for an inherited posture on an operator-public profile was
not captured from a running `serve` invocation; it is covered by the unit
test at `rust/src/runtime.rs:4906`, which asserts that the notice is limited
to operator-public profiles, and by the rendering path it shares with the
existing public-listener warning.

The 64-connection fan-in was checked against one provider with two enabled
accounts at the default pool size of 32. A configuration that reaches the
same total through a different account and pool-size split was not separately
exercised; the arithmetic is a sum over the enabled accounts of one provider
and the unit test at `rust/src/deployment.rs:807` covers both the satisfied
and the short side of it.

No measured envelope is claimed. A declared public posture is an intent and a
set of declared facts; the measurement milestone is separate and stays
blocked on representative hardware.

## 5. Invariant review

- A `local` instance is unchanged. The leaf defaults to `inherit`, which
  derives `Local` under a `local` profile, runs no check, and changes no
  default, timeout, pool size, admission decision, or response status. The
  `rust/tests/deployment_profile.rs` suite passes with its existing
  assertions unmodified.
- One authority. Only `rust/src/deployment.rs` parses, resolves, or renders a
  posture literal, and the tooling guard pins the set of modules that may
  mention the vocabulary.
- A posture is never a permission. It widens no authentication, no
  authorization, no model policy, no budget rule, and no exposure. It is
  read at load, at generation construction, and by two diagnostics; no
  request path reads it in this milestone.
- A prerequisite is attached to an explicit declaration. An existing
  operator-public instance that never writes the leaf keeps starting exactly
  as it does today, and the unit test at `rust/src/deployment.rs:771` proves
  the inherited posture never reaches the prerequisite set.
- Diagnostics are secret-free and bounded. A refusal names a configuration
  key and a threshold; an unrecognised value is bounded by the module's own
  `bounded_value` helper before it is echoed.
- `deployment::resolve` keeps its present signature and meaning. The
  capacity vocabulary is a separate resolver beside it, not a replacement.
- The concurrency authorities are untouched. The single SQLite gate, the
  streaming bridge, the `current_thread` runtime, and the routing selection
  lock are unchanged, and ADR-0013 decision 7 is preserved.

## 6. Failure and recovery review

- Resolution is pure and total. An absent leaf cannot fail, an unrecognised
  value fails validation with the accepted set, and a declared value fails
  only through one prerequisite naming one key.
- A reload that changes only this leaf is `RestartRequired`, so no in-flight
  request observes two postures. A live provider reload that would leave a
  declared public posture short of its fan-in is refused by candidate
  validation rather than published.
- Restart: the posture is a configuration fact, not stored state. A restart
  re-resolves it and re-runs the same checks.
- Contention and resource release: not applicable. The resolver reads no
  resource and holds no lock.
- Malformed input: an unrecognised leaf is refused with the accepted
  vocabulary and a bounded echo of the offending value.
- Unauthorised input: the posture is read from the operator's own
  configuration file, which the operator controls. No request supplies it.
- Generation construction: a direct Rust caller handing an unvalidated
  configuration to the generation factory is refused by the same accessor,
  so a declared posture can never reach a published generation unchecked.

## 7. Migration and compatibility review

No migration, no stored state, and no schema change. The leaf is additive and
defaults to `inherit`, which reproduces today's behavior exactly, including
for an operator-public instance. No existing configuration key changes
meaning.

The one compatibility surface is the diagnostic: `eggpool check-config` now
prints one additional line, and `eggpool serve` may print one additional
stderr notice on an operator-public instance whose posture is inherited.
Neither line changes a status code, a body, or a route.

The configuration template is a pinned runtime asset, so the template edit
changed `rust/assets/runtime-manifest.json`. The manifest hash was updated to
the new template digest, and the pinning test
`rust_owned_runtime_assets_are_complete_and_hash_locked` verifies the
digest rather than the template's contents.

## 8. Security review

- Authentication: unchanged. The posture is read at load and never from a
  request.
- Authorization: unchanged. No posture widens a scope, a budget, a model
  policy, or an exposure rule.
- Secret handling: the refusal texts are static constants naming
  configuration keys. An account name, a credential, an upstream URL, and an
  environment value are all absent from every refusal, and the unit test at
  `rust/src/deployment.rs:807` asserts that the diagnostic carries none of
  them.
- Disclosure: the diagnostics expose a posture, a declaration, and a
  threshold. They expose no operator fact beyond the configuration the
  operator wrote.
- Denial of service: the checks are pure arithmetic over the configuration;
  they add no work to the request path.
- Audit: the milestone adds no write and therefore no audit row.

## 9. Documentation and operations

- `docs/deployment.md` gains a `Capacity posture` subsection that states the
  three values, the three prerequisites, the `check-config` line, the
  restart classification, and the statement that a posture is intent rather
  than a measured envelope.
- `rust/config.example.toml` documents the leaf, the three values, the
  prerequisite set, and the local-versus-public intent.
- `AGENTS.md` is unchanged: the posture adds no module to the runtime map and
  no convention that the conventions list does not already carry.
- Guards: `tests/tooling/test_deployment_profile_vocabulary.py` pins the
  vocabulary owner set, the exact accepted values, the restart classification,
  and the template's documented leaf. The plan's work package E guard is the
  first of those.
- The existing profile guard was repaired rather than replaced: the module
  now owns two vocabularies, so the parser is identified by the literal it
  renders instead of by its position in the file.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|---|
| low | The startup notice for an inherited posture on an operator-public profile was not captured from a running `serve` invocation | The notice is covered by a unit test and shares the rendering path with the existing public-listener warning, but it was not observed live | A future milestone that touches the startup surface may capture it; nothing depends on it today |
| low | The fan-in arithmetic was exercised through one account-count and pool-size split | The sum is a plain product of enabled accounts and `max_connections` on one provider; the satisfied and the short side are both tested, but not a second split | None required; the constant is the operator-visible contract |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 001 is closed, and the next dependency may proceed. The milestone's
exit conditions are met: the vocabulary has one owner; `local` and `inherit`
are byte-identical in behavior to the baseline; a declared public posture
with default pool settings refuses to start naming the key; and the
diagnostic distinguishes a declared posture from an inherited one.

The deferred work the roadmap records for this milestone — any
posture-dependent default that changes a request decision — stays deferred
to milestone 004, which may now proceed because its hard dependency is
closed.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M001 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/deployment-capacity/001-status.md`, and names the milestone in
the deployment-capacity subsystem row;
`plans/subsystems/deployment-capacity-roadmap.md` moves row 1 from `ready` to
`closed` with the closure-record path; and
`plans/implementation/deployment-capacity/001-capacity-posture-and-public-prerequisites.md`
moves its status from `ready` to `implemented`.