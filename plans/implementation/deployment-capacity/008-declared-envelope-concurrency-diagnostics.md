# Deployment Capacity Milestone 008 — Declared envelope concurrency diagnostics

Status: implemented

Repository baseline: `5fd49b5b`

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-8--declared-envelope-concurrency-diagnostics`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13–14: an optional profile is inert unless selected and fully configured)
- `plans/000-long-term-specification.md#5-performance-posture` (the SQLite gate, streaming bridge, `current_thread` runtime, and routing selection lock remain evidence-gated)
- `plans/003-planning-process.md` (bounded milestones, typed dependencies, evidence-gated closure)

Applicable ADRs:

- `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` (conditional principle: runtime or ceiling changes remain evidence-gated; this milestone is diagnostic-only and grants no such authorization)
- `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` (accepted; storage topology is unchanged)

Primary class: polish

## 1. Objective

Add a secret-free, non-blocking diagnostic for an explicitly declared `public` capacity posture. It reports the effective global admission rate and the concurrency implied by that rate under a clearly labeled, one-second illustrative duration assumption. The result is a scenario calculation—not observed concurrency, available capacity, an SLA, or a guarantee. It adds no refusal, warning escalation, or runtime/transport change.

## 2. Why this milestone is ready

There are no hard dependencies: the diagnostic is a pure projection of already-resolved configuration and does not need hardware or performance measurements. The effective-rate policy, capacity posture, `check-config` output, and ordinary `serve` startup path already exist. `deployment.capacity` is restart-required, so the plan preserves the active-generation boundary without adding reload behavior.

The blocked public-serving measurement and runtime work are not prerequisites for this informational projection. They remain separate work under `public-deployment` M008 and deployment-capacity M009; neither is authorized by this plan. The conditional principle in ADR-0039 applies to any later runtime or ceiling change, not to this diagnostic.

Stable interfaces and owners:

- Capacity resolution and constants: `rust/src/deployment.rs` (`ResolvedCapacity`, `resolve_capacity`, `PUBLIC_GLOBAL_REQUESTS_PER_MINUTE`, `check_capacity_prerequisites`).
- Effective rates: `rust/src/request/admission_fairness.rs::resolve_effective_policy`.
- CLI config projection and serve startup: `rust/src/runtime.rs`.
- Published-generation capacity snapshot and restart classification: `rust/src/runtime_lifecycle/generation.rs` and `rust/src/config_reload_policy.rs`.
- Existing CLI integration target: `rust/tests/capacity_posture.rs` (`capacity_posture`).

## 3. Current implementation evidence

- `rust/src/deployment.rs::check_capacity_prerequisites` counts enabled accounts per provider, multiplies each provider's count by that provider's `max_connections`, takes the largest provider result, and requires that arithmetic to reach `PUBLIC_MIN_UPSTREAM_FAN_IN` (64). It is not summed across providers and is not a physical pool count or throughput guarantee.
- `rust/src/providers/client_pool.rs::ProviderClientPool::from_config` builds one direct client per provider and adds a separate account client only for an account with a resolved proxy. `get_client` returns that account client when present and otherwise returns the shared provider client. Direct accounts therefore do not each own an independent physical pool. Do not label the prerequisite product as available connections or use it to calculate a physical open-stream bound.
- `rust/src/request/admission_fairness.rs::resolve_effective_policy` owns rate precedence. For declared public capacity, the configured global rate wins when present; otherwise the code-owned global fallback is `PUBLIC_GLOBAL_REQUESTS_PER_MINUTE` (180,000/minute). The per-principal rate is a separate bucket: its configured value and member tier resolve separately, with the public per-principal fallback of 120/minute only when applicable. A principal-only configured rate does not become the global rate; the public global fallback resolves independently.
- `rust/src/server/mod.rs::eggserve_runtime_config` currently sets the downstream connection and in-flight request ceilings to 1,024 each. These are separate from provider-client pools and the enabled-account prerequisite arithmetic.
- `rust/src/request/resource_budget.rs` and `rust/src/server/middleware.rs` reserve aggregate bytes for retained ingress request bodies while the body is collected. This byte budget is not a live-stream counter and does not yield an open-stream limit by dividing by an assumed average body size.
- `rust/src/runtime.rs::check_config` reports the posture resolved from the config file being inspected. The existing `inherited_capacity_notice` only warns about an operator-public instance with an inherited posture; it does not report sizing for a declared-public posture.
- `rust/src/runtime_lifecycle/generation.rs` stores the capacity resolved from a candidate configuration. `rust/src/config_reload_policy.rs` classifies `deployment.capacity` as `RestartRequired`; a changed file or `check-config` result must not be represented as changing an already-running generation. A historical on-prem loopback measurement exists, but it is not a measurement of the declared-public posture and is not an input to this diagnostic.

## 4. Invariants that must not regress

- The new line is emitted only for `ResolvedCapacity::is_declared_public()`. `local` and `inherit` retain their current output; the existing inherited-public warning remains unchanged.
- A declared-public configuration that currently passes validation continues to pass. The diagnostic is never a prerequisite, refusal, warning escalation, or threshold.
- The three-valued capacity posture remains single-owned in `rust/src/deployment.rs`; do not add configuration leaves or durable state.
- Use the effective global admission rate, not the per-principal rate, for the scenario calculation. Do not reimplement policy precedence in either renderer.
- Label the one-second duration as an illustrative assumption, not an observed mean. The derived scenario is not actual load or capacity evidence.
- Do not describe the account-count × `max_connections` prerequisite arithmetic as a physical pool, available fan-in, or guarantee. Do not derive an open-stream bound from the raw-body byte budget.
- No ceiling, body budget, runtime flavor, retention window, cap, queue, storage topology, or request behavior changes. Diagnostics remain secret-free.

## 5. Scope

### In scope

- One pure shared projection for explicitly declared public capacity: effective global requests/minute, its requests/second conversion, the one-second scenario assumption, and the resulting illustrative concurrency.
- One code-owned `PUBLIC_CAPACITY_DIAGNOSTIC_SCENARIO_SECONDS = 1` constant, documented as a scenario input rather than a measurement or a value selected from benchmark evidence.
- One informational line in `eggpool check-config` and one in the actual serving process's startup output, only for declared-public capacity. In detached mode the latter is emitted by the child after its own config load, not by the pre-detach parent.
- A precise operator-guide explanation of the formula and the distinct downstream, provider-pool, and raw-body limits.
- Focused unit and CLI tests for effective-rate precedence, the calculation, output gating, and the existing restart boundary.

### Explicitly out of scope

- Raising or lowering `max_connections`, `max_in_flight_requests`, or any provider-pool setting; changing runtime flavor; or conducting performance qualification. ADR-0039 and deployment-capacity M009 own any later runtime/ceiling decision, subject to their evidence gate.
- Any refusal, new prerequisite, warning escalation, concurrency cap, queue, overflow policy, or actual open-stream/throughput claim.
- Treating enabled-account prerequisite arithmetic as physical pool capacity, or comparing it to scenario concurrency as a shortfall test.
- Adding the raw-body budget to an open-stream equation, or changing its process-wide or per-principal behavior (`request-admission-wire` M013 owns its separate scope).
- Retention pacing (deployment-capacity M003, closed), storage topology (ADR-0038), or changes to the `local`/`inherit` runtime envelope.
- Unrelated roadmap or registry changes.

## 6. Required production changes

**Projection and ownership.** Add one pure projection adjacent to the capacity resolver in `rust/src/deployment.rs`. It must consume the effective global rate from the authoritative policy in `rust/src/request/admission_fairness.rs::resolve_effective_policy` (extract a narrow shared helper there if needed); do not duplicate precedence in a renderer. For declared public capacity, calculate:

```text
scenario concurrency = effective global requests per minute / 60 × 1 second
```

The projection returns enough typed facts for both surfaces to render the same values. It does not return an available-pool value or a shortfall flag. Non-public/inherited capacity produces no new diagnostic.

**Operator surface.** Add one informational line to `check-config` and to the actual serving process after it loads its startup configuration and before it calls `server::run_with_digest`. It states the effective global rate, labels the `1 second` scenario assumption, and reports the calculated scenario concurrency. It must not imply that the scenario is measured or achievable. In detached mode, do not emit this line from the foreground parent before it spawns the server: the child rereads the config path. Build the line from the exact `Config` instance passed to `server::run_with_digest` and initial generation construction; do not reread it. The detached child writes the line to its configured startup log; `--verbose` foreground startup writes the same line to the terminal. Preserve the existing inherited-capacity warning and all existing local/inherit lines.

**Storage, migration, and security.** None. No table, column, migration, configuration leaf, secret-bearing input, request-path check, or retained runtime metric.

## 7. Ordered work packages

### Work package A — Effective-rate scenario projection

Intent: make the arithmetic single-owned and faithful to the existing effective admission policy.

Required changes:

- Implement the pure projection and one-second scenario constant. Resolve the global bucket through the existing effective-policy authority: explicit configured global rate wins; when it is unset for a declared public posture, the code-owned public global default supplies it. Keep the principal bucket distinct; a principal-only configured rate does not become the global input.
- Return no new projection for `local` or `inherit`. Do not compute, label, or expose the account prerequisite product as available physical capacity.
- Add unit tests for the public global fallback (including a principal-only configured rate), an explicit global override, the one-second arithmetic, and absence outside declared public posture.

Acceptance evidence: tests prove the default global rate resolves to 180,000/minute (3,000/second), an explicit global value is preserved, a principal-only setting does not become the global input, and the projection is absent for `local` and `inherit`.

### Work package B — CLI and startup projection

Intent: show the same projection in config preflight and at startup without confusing file state with a live generation.

Required changes:

- Add the line to `eggpool check-config` only for declared-public capacity. Emit the startup line from the actual serving process after its config load, using the exact `Config` passed to `server::run_with_digest`; in detached mode this is the child, not the foreground pre-detach parent.
- Preserve all existing output for `local` and `inherit`, including the existing inherited-public warning. Do not turn an informational line into validation or admission behavior.
- Keep `deployment.capacity` restart-required. `check-config` describes the file it reads; after an on-disk edit, a running process continues using its published generation until restart. Do not add live-reload refresh or claim the two outputs stay synchronized after file changes.
- Extend `rust/tests/capacity_posture.rs` to assert the declared-public line and its absence for local/inherited cases. Add a focused `runtime.rs` unit test for the serve-start projection gate and rendered scenario facts.

Acceptance evidence: the existing valid declared-public fixture remains accepted; CLI and startup tests assert the new line only for explicit public capacity and prove the child-side startup formatter consumes the same config snapshot passed to server construction; current local/inherit lines and inherited warning are unchanged; the reload classifier still requires restart.

### Work package C — Operator guide

Intent: explain the scenario calculation without conflating independent resource bounds.

Required changes: update `docs/deployment.md` with the rate × one-second scenario formula, the explicit non-measurement caveat, and a distinction between (1) EggServe's downstream connection/in-flight ceilings, (2) each provider client's pool limit and the direct-account shared-client topology, and (3) the aggregate retained-ingress-byte reservation. Explain that the existing per-provider enabled-account × `max_connections` prerequisite is validation arithmetic, not a physical connection count. Do not state `open streams <= min(transport ceiling, fan-in, raw-body budget / average body)` or another single bound unsupported by these facts.

Acceptance evidence: the guide gives the formula once, labels the duration as an illustrative assumption, distinguishes the independent limits, makes no public-performance claim from the historical on-prem measurement, and passes the release-doc validator.

## 8. Failure, cancellation, restart, contention semantics

The projection is pure and is called only after capacity/config resolution; it adds no request-path work, shared mutable state, or failure behavior. Any existing config-resolution error remains owned by the current caller. The startup line is emitted by the serving process from the exact `Config` passed to `server::run_with_digest` and initial generation construction. In detached mode, that is the child after its own config load, not the foreground parent's earlier pre-detach snapshot. `check-config` independently projects the file it reads and may therefore show a next-start configuration that differs from a still-running process. Since `deployment.capacity` is restart-required, rehash does not publish a changed posture. No request, stream, body reservation, pool, cancellation, or contention behavior changes.

## 9. Compatibility and migration

No schema or migration, no new config leaf, and no reload-policy change. `check-config` and the actual serving process's startup output gain one informational line only for explicitly declared public capacity. Existing local/inherit output and the inherited-public warning stay unchanged. A configuration that currently passes remains accepted; the diagnostic never changes an exit status. The scenario is not an SLA, measurement, throughput prediction, or capacity guarantee.

## 10. Required tests

- `rust/src/request/admission_fairness.rs` unit tests: explicit global rate precedence, declared-public global fallback, and principal-only configuration not being used as the global rate.
- `rust/src/deployment.rs` unit tests: scenario arithmetic from the effective global rate and no projection for `local`/`inherit`.
- `rust/tests/capacity_posture.rs` (`capacity_posture` target): `check-config` shows the line for valid declared public and does not add it for local or inherited posture; the valid public configuration remains accepted.
- `rust/src/runtime.rs` unit tests: startup projection is present only for declared public and preserves the existing inherited-warning behavior.
- `rust/src/config_reload_policy.rs::tests::capacity_posture_changes_require_a_restart`: retain and run the existing restart-boundary test; no reload behavior is added.
- No body-budget or physical-capacity test is required because those owners and behaviors are unchanged. Rust tests run serially.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib request::admission_fairness -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib deployment -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib runtime::tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib config_reload_policy::tests::capacity_posture_changes_require_a_restart -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
uv run python scripts/validate_release_docs.py
```

Run the release-doc validator because work package C changes `docs/deployment.md`. No hardware qualification or performance measurement is part of this milestone.

## 12. Documentation updates

- `docs/deployment.md` — the scenario formula and separation of prerequisite arithmetic, provider-client topology, downstream ceilings, and the raw-body byte budget.
- `CHANGELOG.md` — one entry for the non-blocking diagnostic, explicitly described as scenario-only.
- No configuration example change: no configuration leaf or behavior is added.
- Reconcile roadmap and registry statuses at closure under the planning lifecycle.

## 13. Acceptance criteria

- A declared-public configuration prints the effective global rate and the scenario concurrency at the explicitly labeled one-second assumption in `check-config` and the actual serving process's startup output (the detached child log, or the `--verbose` foreground terminal).
- The effective global rate honors the configured global value and public fallback; a principal-only rate is not treated as the global rate.
- `local` and `inherit` output is unchanged, including the existing inherited-public warning; valid declared-public configuration remains accepted.
- The output never claims physical provider-pool availability, a fan-in shortfall, an open-stream limit, a measurement, an SLA, or a guarantee.
- The guide contains no raw-body-budget/average-body open-stream formula and distinguishes the resource limits without inventing a unified bound.
- No runtime, transport, body-budget, reload, storage, or request behavior changes; focused and required Rust validations pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- an implementation would need to claim physical pool availability or actual open-stream capacity from the enabled-account prerequisite arithmetic;
- the diagnostic is treated as a measured generation duration, throughput prediction, SLA, guarantee, refusal threshold, or permission to change a runtime/ceiling;
- producing the line requires a new config leaf, live-reload behavior, or a change to the raw-body budget;
- a representative-performance claim is requested without the separate evidence gate and owner;
- a guard would have to be weakened to pass.

## 15. Closure evidence required

- Focused tests for rate precedence, scenario arithmetic, declared-public gating, and the restart-required classifier, with command results.
- The `capacity_posture` CLI test showing the line only for declared public, valid public acceptance, and unchanged local/inherit output.
- The documentation diff and a check that the guide describes the fan-in prerequisite as arithmetic, separates raw-body bytes from open streams, and labels the scenario assumption rather than a measurement.
- The required Rust validation results. State explicitly that no hardware/performance measurement was required or performed by this milestone.

## 16. Handoff notes

- The one-second scenario is a code-owned illustrative input, not a benchmark result or observed mean. Keep the label visible wherever the result appears.
- Use one shared projection and the effective global-rate authority. Do not make two renderers recompute the formula or add a fan-in shortfall flag.
- `deployment.capacity` remains restart-required. `check-config` describes the file read; the serving process startup line describes the same config snapshot passed to initial generation construction. In detached mode it is not emitted from the parent before the child rereads the file.
- ADR-0039's conditional principle does not authorize runtime work here. The evidence-gated runtime/ceiling milestone remains separate and blocked until its stated prerequisites are met.
- Preserve unrelated worktree changes, including `artifacts/eggpool-eggfetch-030`; do not stage them.
- Rust tests run serially (`--test-threads=1`).