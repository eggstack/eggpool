# Deployment Capacity Milestone 1 — Capacity Posture and Public Prerequisites

Status: implemented

Repository baseline: `987c8398` (branch `feat/routing-exposure-provider-family-correction`),
schema head v86. This milestone claims no migration: it adds no storage.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-1--capacity-posture-vocabulary-public-prerequisites-and-diagnostics`
- `plans/subsystems/deployment-capacity-roadmap.md#5-target-architecture`
- `plans/subsystems/deployment-capacity-roadmap.md#6-dependency-graph`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture`
- `plans/000-long-term-specification.md#6-non-goals`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (accepted): the profile authority and its fail-closed prerequisite pattern.
  Decision 7 is preserved — this milestone changes no concurrency authority.
- None required as scoped. Stop (§14) if review treats a second declaration
  axis as amending ADR-0013's profile model; that needs its own record.

Primary class: capability

## 1. Objective

Add a capacity posture beside the deployment profile: one vocabulary, one
resolution, one diagnostic, and a fail-closed prerequisite set that a
declared public posture must satisfy before the instance starts.

At the end of this milestone an operator can write
`[deployment].capacity = "public"` and learn, from a refusal or from
`eggpool check-config`, exactly which configuration key stands between the
instance and the public capacity envelope. Nothing on the request path
changes: `local`, an absent leaf, and an inherited posture behave exactly as
they do at baseline.

## 2. Why this milestone is ready

Hard dependency closed: `public-deployment` M001 shipped the deployment
profile selector, its fail-closed prerequisite set, and the single
`rust/src/deployment.rs::resolve` entry point that configuration validation,
`eggpool check-config`, and generation construction all call.

No interface dependency: the covered surface is configuration plus two
read-only diagnostic paths.

## 3. Current implementation evidence

- `rust/src/deployment.rs` owns the vocabulary: `DeploymentProfile`
  (`Local`, `PublicInvited`, `PublicPaid`), `ALL`, `as_str`, `parse`,
  `is_operator_public`, `DeploymentProfileError::MissingPrerequisite`,
  `check_prerequisites`, and `resolve(value, config)`.
- `rust/src/config.rs::DeploymentConfig` holds one `profile: String` with
  `Default` returning the canonical profile; `Config::validate` and the
  generation factory resolve it through `deployment::resolve`.
- `rust/src/config.rs::Config::deployment_profile()` parses the raw value and
  documents that *which* profile is configured is separate from whether the
  instance may start under it.
- `rust/src/config_reload_policy.rs` carries
  `("deployment.profile", ReloadDisposition::RestartRequired)`;
  `providers.<provider_id>` and the `providers.` prefix are `Live`.
- `rust/src/runtime.rs::check_config` prints
  `Deployment profile: <value>`; `warn_public_listener_posture` and
  `should_warn_public_listener` show the existing startup-warning pattern.
- `rust/config.example.toml` documents `[deployment]`; `rust/build.rs` and
  `rust/build_support.rs` track the example as a build input and embed it for
  `eggpool init-config`.
- `rust/tests/deployment_profile.rs` is the integration target that boots a
  server per profile; it asserts the missing-prerequisite message shape.
- `rust/src/model_policy.rs::with_operator_public_member_rate_defaults` is the
  precedent for a code-owned default that applies only on an operator-public
  profile and only when the operator configured nothing. This milestone adds
  no default of that kind; M004 does.

## 4. Invariants that must not regress

- A `local` instance is unchanged: no default, timeout, pool size, admission
  decision, or response status moves.
- One authority: only `rust/src/deployment.rs` parses, resolves, or renders a
  posture literal. No other module matches `"public"` or `"inherit"`.
- A posture is never a permission and never widens exposure, authentication,
  authorization, or budget enforcement.
- A prerequisite is attached to an explicit declaration: an existing
  `public-invited` or `public-paid` instance that never writes the new leaf
  keeps starting exactly as it does today.
- Diagnostics are secret-free and bounded: keys and counts, no account, no
  credential, no upstream URL.
- `deployment::resolve` keeps its present signature and meaning, so every
  existing caller and test stays valid.

## 5. Scope

### In scope

- `[deployment].capacity` with `inherit` (default), `local`, `public`.
- `ResolvedCapacity { posture, declaration }` and `deployment::resolve_capacity`.
- The three public prerequisites and their refusal messages.
- `eggpool check-config` output, one startup warning, one config template.
- Restart-required reload classification for the new leaf.

### Explicitly out of scope

- Any posture-dependent request-path default (M004).
- Changing provider pool sizes or timeouts automatically (M004 and the
  operator template; this milestone only checks them).
- Raising the downstream transport ceiling.
- A second SQLite connection (M005).
- Measurement claims (M006).

## 6. Required production changes

**`rust/src/deployment.rs`** — add `CapacityPosture` (`Local`, `Public`) with
`ALL`, `as_str`, `parse`; `CapacityDeclaration` (`Inherited`, `Declared`);
`ResolvedCapacity`; and `resolve_capacity(&Config) -> Result<ResolvedCapacity,
DeploymentProfileError>`. `inherit` derives the posture from the profile
(`Local` profile -> `Local`, operator-public -> `Public`) and returns
`Inherited`. An explicit value returns `Declared` and runs
`check_capacity_prerequisites`.

**Prerequisite constants and checks** — `PUBLIC_MIN_UPSTREAM_FAN_IN: usize = 64`
and `PUBLIC_MAX_POOL_TIMEOUT_S: f64 = 10.0`, with a capacity prerequisite
vocabulary rendered as configuration keys:

1. one enabled provider whose enabled accounts sum to at least
   `PUBLIC_MIN_UPSTREAM_FAN_IN` in `max_connections`;
2. `providers.<id>.pool_timeout_s <= PUBLIC_MAX_POOL_TIMEOUT_S` on every
   enabled provider;
3. at least one declared admission rate:
   `[admission_fairness].requests_per_minute_per_principal > 0` or
   `[admission_fairness].global_requests_per_minute > 0`.

Each refusal reuses `DeploymentProfileError::MissingPrerequisite` with a
`prerequisite` string naming the key and the shortfall count only.

**`rust/src/config.rs`** — `DeploymentConfig` gains `capacity: String` with a
documented default of `"inherit"`; `Config::validate` calls
`deployment::resolve_capacity` after the existing profile resolution so the
same value cannot load in one path and be refused in another; a
`Config::capacity()` accessor delegates to `resolve_capacity` and documents
that it is deterministic and I/O-free.

**`rust/src/config_reload_policy.rs`** — one row
`("deployment.capacity", ReloadDisposition::RestartRequired)` beside the
profile row, with a comment stating the same reason: an in-flight request must
not observe two postures.

**`rust/src/runtime.rs`** — `check_config` prints a second line,
`Capacity posture: <posture> (<declared|inherited>)`, and a new
`warn_inherited_capacity_posture` emits one bounded stderr notice when the
profile is operator-public and the posture is inherited, naming the key that
declares it. Both render through `deployment.rs` accessors only.

**Templates** — `rust/config.example.toml` documents the leaf, the three
values, the prerequisite set, and the local-versus-public intent. The build
inputs in `rust/build.rs` / `rust/build_support.rs` already track the file;
no second copy is created.

## 7. Ordered work packages

### Work package A — Vocabulary, resolution, and prerequisites

Intent: one authority that answers "what capacity posture is in effect, and
was it declared?".

Required changes: the types and `resolve_capacity` above; pure, no I/O;
`inherit` cannot fail; an explicit value validates its prerequisites.

Acceptance evidence: unit tests in `rust/src/deployment.rs` covering all
three values against `local`, `public-invited`, and `public-paid`, plus each
prerequisite satisfied and violated. A test asserts that `inherit` on an
operator-public profile resolves `Public`/`Inherited` and never fails.

### Work package B — Configuration leaf, validation, and reload row

Intent: the value loads once and is classified once.

Required changes: the leaf and default; the `Config::validate` call; the
reload row; `Config::capacity()`.

Acceptance evidence: a config without the leaf resolves `inherit`; an unknown
value is refused with the accepted vocabulary; `classify_transition` reports
`RestartRequired` when only `deployment.capacity` changes; the existing
`deployment.profile` cases are unchanged.

### Work package C — Operator surfaces

Intent: the posture is visible and its absence is explained.

Required changes: the `check_config` line; the inherited-posture warning.

Acceptance evidence: `eggpool check-config` output contains the posture and
declaration for all three values; the warning fires only for an
operator-public profile with an inherited posture; neither line prints an
account, a key, or a URL.

### Work package D — Template and operator documentation

Intent: the operator learns the intent split from the template itself.

Required changes: `rust/config.example.toml`; a `docs/deployment.md`
subsection stating what a public posture optimises for, that `local` is
unchanged, and that measurement is a separate milestone.

Acceptance evidence: the example parses; `eggpool init-config` emits the
documented leaf; `scripts/validate_release_docs.py` passes for the touched
release docs.

### Work package E — Compatibility and regression tests

Intent: prove that nothing on the request path moved.

Required changes: a focused target `rust/tests/capacity_posture.rs` for the
pure cases, and additions to `rust/tests/deployment_profile.rs` proving an
operator-public instance with no capacity leaf still starts and serves.

Acceptance evidence: the new target passes serially; the deployment-profile
target passes with its existing assertions unmodified.

## 8. Failure, cancellation, restart, contention semantics

Resolution is pure and total: an absent leaf cannot fail, an unknown value
fails validation with the accepted set, and a declared value fails only
through a prerequisite naming one key. A reload that changes only this leaf
is `RestartRequired`, so no in-flight request observes two postures. A live
provider reload that would leave a declared public posture short of its fan-in
must be refused by the existing candidate validation rather than published;
the plan requires a test for that composition because `providers.*` is `Live`
while the posture is not.

## 9. Compatibility and migration

No migration. Every existing configuration remains parseable: the leaf is
additive and defaults to `inherit`, which reproduces today's behavior exactly,
including for operator-public instances. No existing key changes meaning. The
accepted vocabulary is stated in the refusal and in the template so an
operator cannot guess a fourth value.

## 10. Required tests

- `rust/src/deployment.rs` unit tests: three values x three profiles; each
  prerequisite violated and satisfied; bounded refusal text.
- `rust/src/config_reload_policy.rs` unit tests: the new restart-required row.
- `rust/tests/capacity_posture.rs` (new target): `check_config` rendering and
  the inherited-posture warning, driven through the public accessors.
- `rust/tests/deployment_profile.rs` (existing target): an operator-public
  instance with no capacity leaf starts and serves a request.
- `rust/tests/server_transport.rs` or the router-level harness already used by
  `rust/tests/dashboard_public_model_page.rs` only if a surface needs a live
  server; prefer pure tests.

All Rust suites run serially (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test deployment_profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `docs/deployment.md`: the capacity posture, its three values, its three
  prerequisites, and the statement that a public posture is an intent plus
  defaults, not a measured envelope.
- `rust/config.example.toml`: the leaf with its comment block.
- `AGENTS.md`: no change is expected; if the posture becomes a review-index
  entry, add one line under the conventions list rather than a paragraph.

## 13. Acceptance criteria

- `[deployment].capacity` accepts exactly `inherit`, `local`, `public`.
- `inherit` and `local` produce byte-identical runtime behavior to baseline.
- A declared public posture with default provider pools refuses to start,
  naming `providers.<id>.max_connections` and the shortfall.
- A declared public posture with a `pool_timeout_s` above 10 seconds refuses,
  naming `providers.<id>.pool_timeout_s`.
- A declared public posture with no admission rate refuses, naming both
  accepted keys.
- `eggpool check-config` states the posture and whether it was declared.
- One module owns the vocabulary; a repository-text test proves no second
  module matches the literals.

## 14. Stop conditions

Stop and report rather than improvise when: review treats the second axis as
amending ADR-0013 (write an ADR and stop); the posture must be live-reloadable
(that is a reload-boundary change); a prerequisite needs a fact the
configuration cannot express; a provider leaf turns out not to be `Live`;
`deployment::resolve`'s signature would have to change to carry the posture;
or the work expands into request-path defaults (M004) or storage (M005).

## 15. Closure evidence required

The closure record must contain: the implementation commit(s); a
requirement-to-evidence matrix covering the seven acceptance criteria; the
exact refusal text for each prerequisite; the `check-config` output for all
three values; the reload classification evidence; the unchanged-`local`
evidence; the commands run with their results, labelled local; and any
unresolved finding with its severity.

## 16. Handoff notes

- Rust tests are serial; do not parallelise the suite.
- `rust/build.rs` embeds the example config, so a template edit changes a
  build input and may invalidate a checksum test.
- `rust/tests/deployment_profile.rs` boots real servers with a temporary
  home; keep its existing helpers and do not weaken its assertions.
- Do not add a posture literal to any module other than
  `rust/src/deployment.rs`; the guard in work package E is what keeps that
  true.
- The `artifacts/eggpool-eggfetch-030` submodule is expected to show as
  modified in `git status`; never stage it.
