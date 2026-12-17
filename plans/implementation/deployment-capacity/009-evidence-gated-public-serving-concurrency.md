# Deployment Capacity Milestone 009 — Evidence-gated public serving concurrency

Status: closed — negative outcome; the comparison supports no runtime or transport change, and the implementation was reverted

Repository baseline: `203ec895` plus the accepted ADR-0039 and the planning corrections registered with this plan.

Source roadmap: `plans/subsystems/deployment-capacity-roadmap.md` (milestone 9).

Long-term references: `plans/000-long-term-specification.md` §§2, 5–6; `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md` decision 7; `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md`; `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md`.

Primary class: capability

## 1. Objective

Establish whether a posture-scoped runtime and transport change improves a
declared-public serving envelope, and ship only the measured, reviewed choice
if the evidence and safety gates justify it. A negative result is valid
qualification evidence, not permission to ship a speculative change.

## 2. Dependencies and status

**Closed with a negative outcome.** The comparison was run and the
evidence does not support a change, so the milestone records the outcome and
stops; §13 permits exactly this, and §14 requires it. No production runtime,
transport, or configuration change was made.

The hard dependency was met in the form this section allows: `public-deployment`
M008 is still `blocked` on representative hardware, so this milestone
collected its own comparable labeled baseline, explicitly recording
`[deployment].capacity = "public"` rather than inferring it from the exposure
profile. The measurement host was a virtualised Linux guest, not the
reference bare-metal host, so every figure is qualified accordingly and the
plan's §14 stop condition "comparable representative hardware is unavailable"
holds. The separate accepted implementation decision that ADR-0039 requires
before any production change is
`plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`, and it
records the no-go. The closure record is
`plans/closure/deployment-capacity/009-status.md`; the retained evidence is
`artifacts/qualification/deployment-capacity-m009/`.

## 3. Current evidence

`rust/src/main.rs` creates a Tokio `current_thread` runtime before CLI/config
processing. `rust/src/server/mod.rs::eggserve_runtime_config` selects 1,024
connections and 1,024 in-flight requests. `rust/src/deployment.rs` distinguishes
declared public from inherited capacity; `rust/src/config_reload_policy.rs`
requires restart for the capacity leaf. The finite loopback throughput plateau
in `plans/closure/on-prem-concurrency-performance/002-status.md` neither
attributes the bottleneck nor measures a multi-thread candidate. The current
`public-deployment` M008 plan measures the existing runtime, not a candidate.

## 4. Invariants and exclusions

- `local` and `inherit` keep current runtime flavor, transport limits, and
  operator behavior; inherited operator-public is not declared public.
- Keep the single SQLite gate, streaming mpsc bridge, routing selection lock,
  durable budget and generation/lease semantics, provider transport, and
  model-routing behavior unchanged. No multi-node or new config leaf.
- Do not claim a measured SLA; never log credentials, prompts, or bodies.
- Authentication, connection admission, body and rate budgets remain separate
  boundaries. Increased pre-auth connection occupancy requires explicit
  timeout, resource and denial-of-service evaluation.

## 5. Scope and ownership

The existing qualification tooling owns baseline measurement. This milestone
owns a controlled, non-shipping candidate comparison and, only after the
hard evidence gate, any narrowly justified production implementation. Resolve
capacity through `rust/src/deployment.rs`, adapt process entry in
`rust/src/main.rs` and CLI startup as needed, and project transport settings
once into `rust/src/server/mod.rs`; do not create another config authority.
Changes to runtime flavor may require Tokio feature wiring and Cargo lockfile
review. `routing-policy-capacity` M003 owns caps and queues,
`request-admission-wire` M013 owns body-budget isolation, and
`public-deployment` M008 owns the existing baseline harness.

## 6. Required changes

Before any production change, document the exact candidate limits, worker
count/stack policy, prototype revision and benchmark protocol. Choose those
from the experiment and record their evidence, not from this document. The
prototype must be isolated from shipped/default artifacts and use disposable
loopback data; it must not be deployed or treated as an approved production
runtime. The accepted ADR does not itself establish a performance result.
If evidence is favorable and reviewed, select a single coherent, restart-bound
public projection; avoid shipping a raised ceiling or a new runtime alone.

## 7. Ordered work packages

### A — Controlled public baseline and candidate

On representative hardware use `public-deployment` M008's paced-stream
fixture and headroom controls, explicitly declaring public capacity. Compare
the unmodified baseline to the isolated candidate on the same host, revision
lineage, configuration, provider latency and request mix. Measure 64, 256,
and 1,024 simultaneously open streams plus bounded cells above the current
ceiling where safely attainable. Record the actual observed open count and
refusals, completion/terminal markers, throughput, p50/p95/p99 latency,
RSS, CPU, fixture headroom, errors, timeouts, and candidate constants; repeat
the M008 protocol. Record failed or unreachable cells as such. Include finite
and streaming workloads and inspect the SQLite gate and CPU before attributing
a bottleneck. Keep local/inherit controls and baseline artifacts reproducible.
Acceptance: sanitized raw reports and host/config/binary identities permit an
independent same-workload comparison; no incomplete cell is called a pass.

### B — Evidence and security decision

Review capacity, latency, memory, cancellation, pre-auth exhaustion, stack
overhead and local controls against the baseline. Record the concrete values
and a go/no-go decision. A blocked, inconclusive, regressive, or unsupported
candidate does not authorize production changes. If this demands relaxing
another protected boundary or a new public contract, stop for a new decision.
Acceptance: a dated evidence record names the reviewers, the comparison,
tradeoffs, decision, and residual risks; a separate implementation decision is
accepted before production changes. No fabricated threshold or SLA.

### C — Production only after the gate

Implement the selected public pair as one restart-bound projection. Rework
startup so the runtime can be selected after trusted config resolution without
changing command behavior, and ensure spawned tasks and shutdown preserve
their existing ownership. Add focused real-socket limit and runtime-selection
tests, public/inherited/local tests, lease retirement, cancellation, failure,
and graceful-shutdown tests. Exercise default and no-default feature profiles.
Acceptance: selected values and runtime are applied together; local/inherit
remain unchanged, and the candidate result is reproduced in the production
build under the same qualification protocol.

## 8. Failure and concurrency semantics

No reload may mutate runtime flavor or transport ceilings in a running
process; failed or mixed restart-required changes never publish partially.
Generation leases, streaming completion and process shutdown retain current
ownership; a worker panic, client disconnect, failed build, or cancellation
must not leak resources or create a second active generation. Hardware
unavailability blocks the measurement; it never becomes a synthetic pass.

## 9. Compatibility and migration

No schema or new configuration leaf. Restart is required for posture changes
under the existing classifier. No change to local or inherited defaults.
CLI startup and failure codes must remain compatible; document the measured
public limits and actual hardware rather than asserting a universal envelope.

## 10. Required tests

Run `server_transport`, `runtime_lifecycle_r009`, `capacity_posture`,
and the relevant CLI and shutdown tests on real loopback fixtures; add
selection, lease-retirement, cancellation and at-ceiling tests. Compare local
and inherited-public to their current behavior. Test both feature profiles.

## 11. Required verification

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r009 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

For Cargo feature or dependency changes also run `cargo deny --manifest-path
rust/Cargo.toml check`, `cargo build --manifest-path rust/Cargo.toml --locked
--release`, and both `cargo tree --manifest-path rust/Cargo.toml -e features`
and `cargo tree --manifest-path rust/Cargo.toml --duplicates`. Run the actual
hardware protocol and record commands/results separately; tests are not a
substitute for measurements.

## 12. Documentation

Update `architecture/deep-dive-runtime.md`, `architecture/overview.md`,
`docs/deployment.md`, and `CHANGELOG.md` only for the verified shipped result.
Run `uv run python scripts/validate_release_docs.py` for release docs. Update
roadmap and registry with the actual outcome and closure evidence.

## 13. Acceptance

A reviewed comparison supports the exact deployed candidate; public runtime
and ceiling selection is coherent; local/inherit behavior is unchanged;
safety, feature parity and shutdown tests pass; and published measurements are
qualified by hardware/workload. A no-go outcome is recorded without shipping.

## 14. Stop conditions

Stop if baseline or comparable representative hardware is unavailable;
fixtures saturate; measurements fail to justify the change; protected storage,
streaming, routing or lifecycle ownership must change; or a test requires
weakening an invariant. Do not implement a multi-thread runtime on posture
alone or infer a cause from throughput alone.

## 15. Closure evidence

Link the public-deployment baseline, candidate and final-build reports, the
reviewed go/no-go decision, exact constants and feature graph, test commands
and results, local/inherit comparisons, and security/reload/shutdown review.
If rejected, record the negative outcome without claiming the capability.

## 16. Handoff

The experiment was run and the milestone is closed with a negative
outcome: no production change ships, and the implementation that was
prototyped during the milestone was reverted. Rust tests run serially.
Preserve unrelated changes, including `artifacts/eggpool-eggfetch-030`.
