# Deployment Capacity Milestone 008 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/008-declared-envelope-concurrency-diagnostics.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-8--declared-envelope-concurrency-diagnostics`

Repository baseline reviewed: `c5a7b4ed` on branch
feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `a3d2d9ab` — the implementation commit for M008: the declared-public
  scenario projection in `rust/src/deployment.rs`, the scenario line in
  `rust/src/runtime.rs`, the posture-qualification test in
  `rust/src/request/admission_fairness.rs`, the focused target in
  `rust/tests/capacity_posture.rs`, the operator documentation, and the
  implementation plan.
- The commit that carries this record also carries the roadmap row and the
  registry rows.

## 1. Executive finding

The diagnostic milestone is implemented as specified. An explicitly declared
public capacity posture now projects one secret-free, non-blocking scenario
line: the effective global admission rate, a labelled one-second illustrative
scenario duration, and the concurrency that rate implies over that duration.
The line is emitted by `eggpool check-config` and by the actual serving
process.

The projection is a calculation, not a measurement. It selects no runtime
flavor, no transport ceiling, no provider-pool value, and no body budget. It
never refuses a request, never changes an exit status, and never claims
physical capacity. `local` and `inherit` output is unchanged, including the
existing inherited-public warning, and `deployment.capacity` remains
restart-required.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One pure projection for explicitly declared public capacity | `rust/src/deployment.rs:320` | pass | `declared_capacity_scenario` returns `None` unless `ResolvedCapacity::is_declared_public()`. |
| The effective global rate comes from the single precedence authority | `rust/src/deployment.rs:320`, `rust/src/request/admission_fairness.rs:48` | pass | The projection reads `crate::request::resolve_effective_policy`; precedence is not reimplemented. |
| A code-owned one-second scenario input, labelled as a scenario | `rust/src/deployment.rs:296` | pass | `PUBLIC_CAPACITY_DIAGNOSTIC_SCENARIO_SECONDS = 1`, documented as an illustrative input, not a measurement. |
| Scenario arithmetic from the effective global rate | `rust/src/deployment.rs:1426` | pass | `declared_public_scenario_uses_the_effective_global_rate_and_one_second`: 180,000/minute resolves to 3,000/second and a scenario concurrency of 3,000 at the one-second assumption. |
| No projection outside an explicitly declared public posture | `rust/src/deployment.rs:1448`, `rust/src/runtime.rs:4993` | pass | `local_and_inherited_postures_do_not_get_a_scenario`: declared local, inherited local, and inherited public-profile capacity all produce no projection. |
| A principal-only configured rate is not used as the global rate | `rust/src/request/admission_fairness.rs:575` | pass | The per-principal rate resolves to 45 and the global rate stays the code-owned public default. |
| `check-config` shows the line for valid declared public and omits it otherwise | `rust/tests/capacity_posture.rs:101`, `rust/tests/capacity_posture.rs:117`, `rust/tests/capacity_posture.rs:136` | pass | The valid declared-public fixture still validates; local and inherited fixtures gain no line. |
| The serving process emits the line from its own config snapshot | `rust/src/runtime.rs:3071`, `rust/src/runtime.rs:3707` | pass | The line is built from the `Config` passed to `server::run_with_digest`. |
| In detached mode the child emits the line, not the pre-detach parent | `rust/src/runtime.rs:3707`, `rust/src/operations/lifecycle.rs:116` | pass | The parent detaches through `spawn_detached`; the child is launched with `--verbose` and writes the line to its configured log. |
| `deployment.capacity` remains restart-required | `rust/src/config_reload_policy.rs:1195` | pass | The existing classifier test is unchanged and passes. |
| The guide separates the downstream, provider-pool, and raw-body limits and publishes no combined open-stream bound | `docs/deployment.md` | pass | The enabled-account prerequisite is described as validation arithmetic. |
| No physical-pool, fan-in, measurement, SLA, or guarantee claim | `rust/src/deployment.rs:296`, `rust/src/runtime.rs:3071` | pass | The rendered line carries the "not a measurement" label and names no pool, connection count, or guarantee. |
| No hardware or performance measurement was required or performed | Section 4 | pass | The milestone is diagnostic-only; no benchmark ran. |

## 3. Production implementation evidence

- `rust/src/deployment.rs:296` adds the one-second scenario constant; the
  projection type at `rust/src/deployment.rs:304` and the resolver at
  `rust/src/deployment.rs:320` produce the typed facts both surfaces render.
  The resolver converts the per-minute rate with `div_ceil(60)`, so the
  projection never understates the admitted rate, and multiplies it by the
  scenario duration.
- `rust/src/runtime.rs:3071` holds the single line formatter. `check-config`
  prints it for declared public capacity only, and the serving path prints the
  same text from the config it loaded. The pre-detach parent does not print
  it.
- `rust/src/request/admission_fairness.rs` keeps one precedence authority;
  the milestone added a test rather than a second implementation.
- No configuration leaf, migration, table, stored value, request-path check,
  refusal, threshold, queue, body budget, transport limit, or runtime flavor
  changed. The public `FiniteRequest` and `CompactAdmittedRequest` shapes are
  untouched.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --lib -- -D warnings
cargo test --manifest-path rust/Cargo.toml --lib request::admission_fairness -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib deployment -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib runtime::tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib config_reload_policy::tests::capacity_posture_changes_require_a_restart -- --test-threads=1
```

### Results

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --lib -- -D warnings` — passed after the milestone's own
  warning was resolved.
- `--lib request::admission_fairness` — 15 passed, 0 failed.
- `--lib deployment` — 25 passed, 0 failed, run twice with the same result.
- `--lib runtime::tests` — 19 passed, 0 failed. One earlier run failed
  because the milestone's own test expected a warning text without the
  `[deployment]` key; the expectation was corrected and the target passed on
  three subsequent runs.
- `--test capacity_posture` — 9 passed, 0 failed, run three times with the
  same result. One earlier attempt did not compile because a concurrent,
  unrelated edit in `rust/src/server/middleware.rs` referenced a now-private
  helper; it passed once that concurrent edit settled.
- `--lib config_reload_policy::tests::capacity_posture_changes_require_a_restart`
  — 1 passed, 0 failed.

The full workspace matrix, the no-default-features parity checks, the tooling
suite, the release-doc validator, and the runtime-package-boundary validator
were then run over the combined M008 and request-admission-wire M013 change set.

### Full-matrix verification

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

### Full-matrix results

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --workspace --all-targets -- -D warnings` — passed; no warning.
- `cargo check --workspace --all-targets --no-default-features` — passed.
- `cargo clippy --workspace --all-targets --no-default-features -- -D warnings` —
  passed; no warning.
- `cargo test --workspace --all-targets --no-fail-fast -- --test-threads=1` —
  exit status 0; 2,010 passed, 0 failed, 2 ignored. Both ignored cases are
  the repository's pre-existing, explicitly ignored qualifications and not
  this milestone's: the manual file-backed dashboard time-to-first-token
  query-plan qualification, and the Ollama case that needs a local Ollama
  0.17.7 with `nomic-embed-text:latest`.
- `uv run ruff format --check scripts/ tests/tooling/` — passed; 116 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/` — passed; no diagnostic.
- `uv run pyright scripts/` — passed; 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` — 563 passed, 1
  skipped.
- `uv run python scripts/validate_release_docs.py` — passed; 7 documents
  checked, status `pass`.
- `uv run python scripts/validate_runtime_package_boundary.py` — passed;
  status `pass`.
- `git diff --check` — passed; no whitespace defect.

## 5. Invariant review

- The line is emitted only for `ResolvedCapacity::is_declared_public()`;
  `local` and `inherit` output is unchanged and the inherited-public warning
  is preserved. Evidence: `rust/src/runtime.rs:4993`,
  `rust/tests/capacity_posture.rs:101`.
- A configuration that passes validation still passes, and the diagnostic never
  becomes a prerequisite or a refusal. Evidence:
  `rust/tests/capacity_posture.rs:136`.
- The three-valued posture stays single-owned in `rust/src/deployment.rs`; no
  configuration leaf and no durable state were added.
- The effective global rate is read from the one precedence authority; neither
  renderer recomputes the formula. Evidence:
  `rust/src/deployment.rs:320`, `rust/src/request/admission_fairness.rs:48`.
- The one-second duration is labelled as an assumption wherever the result
  appears. Evidence: `rust/src/runtime.rs:3071`.
- The enabled-account prerequisite arithmetic is not described as a physical
  pool, an available fan-in, or a connection count. Evidence:
  `docs/deployment.md`.
- No ceiling, body budget, runtime flavor, retention window, cap, queue,
  storage topology, or request behavior changed.

## 6. Failure and recovery review

The projection is pure and runs after capacity and config resolution, so it
adds no request-path work, no shared mutable state, and no failure behavior.
Any config-resolution error stays with its existing caller. The startup line
comes from the serving process's own config snapshot; `check-config` reads the
file independently and may therefore describe a next-start configuration that
differs from a running process. Because `deployment.capacity` is
restart-required, a rehash never publishes a changed posture. No request,
stream, body reservation, pool, cancellation, or contention behavior changed,
so no recovery path needed a new case.

## 7. Migration and compatibility review

No schema and no migration. No new configuration leaf and no reload-policy
change. `check-config` and the serving startup output gain one informational
line for explicitly declared public capacity only; every other output is
unchanged. The scenario is not an SLA, a measurement, a throughput prediction,
or a capacity guarantee.

## 8. Security review

The diagnostic is secret-free. It prints the effective global admission rate,
the scenario duration, and the derived concurrency. It prints no account
identifier, provider identifier, credential, upstream URL, request body,
prompt, or principal identity, and it reads no secret-bearing input. It adds
no log field and no retained runtime metric.

## 9. Documentation and operations

- `docs/deployment.md` states the two-step formula, labels the one-second
  duration as an illustrative assumption, separates the downstream transport
  ceilings, each provider client's pool limit and shared-direct-client
  topology, and the retained ingress-byte reservation, and publishes no
  combined open-stream bound.
- `CHANGELOG.md` carries one entry for the scenario diagnostic.
- No operator runbook change: the milestone adds no command, no
  configuration, and no recovery step.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The scenario's per-second conversion rounds up, so a configured rate that is not a whole multiple of 60 is projected one request per second above its exact average | The published scenario concurrency can exceed the exact average by less than one request per second | Accepted by design: the projection never understates the admitted rate. No change required. |
| low | The diagnostic reports the rate the admission limiter uses, not a rate the instance has observed serving | An operator may read the line as a measurement | The rendered line carries the "not a measurement" label and the guide repeats the caveat. No change required. |

## 11. Roadmap disposition

Milestone closed. The deployment-capacity roadmap records M008 as closed with
this record. The next dependency, deployment-capacity M009, remains blocked on
the `public-deployment` M008 baseline and representative hardware and gains
nothing from this milestone: the diagnostic authorizes no runtime, transport,
or ceiling change.

## 12. Registry updates

`plans/registry.md` records deployment-capacity M008 as implemented and closed
through this record, and the deployment-capacity roadmap's milestone status
table records M008 as closed. No closed milestone is reopened and no accepted
ADR is changed.
