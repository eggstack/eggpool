# Deployment Capacity Milestone 009 — Closure Status

Status: closed — negative outcome; the comparison supports no runtime or transport change, and the implementation was reverted

Source implementation plan:

- `plans/implementation/deployment-capacity/009-evidence-gated-public-serving-concurrency.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-9--evidence-gated-public-serving-concurrency`

Repository baseline reviewed: `203ec895` on branch
feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `919efca1` — the milestone's only commit, and it carries no production
  change. It holds the non-shipping tooling change and the retained evidence
  tree: the declared-public benchmark fixture
  `tests/tooling/fixtures/qualification/sbc-benchmark-public.toml`, the
  runner's `environment.declared_capacity_posture` record in
  `scripts/qualification_sbc.py` with its four tooling tests, the comparison
  driver, the retained evidence under
  `artifacts/qualification/deployment-capacity-m009/`, ADR-0039, ADR-0040,
  and the implementation plan. No production runtime, transport, or
  configuration change was made: the prototyped implementation was reverted
  and is absent from the tree.
- The commit that carries this record also carries the roadmap row and the
  registry rows.

Decision record:

- `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`
  (accepted) — the separate implementation decision ADR-0039 required before
  any production change. It records the negative outcome.

## 1. Executive finding

M009 ran the comparison ADR-0039 requires and reached a negative outcome,
which this record states rather than approximating with a change. The
milestone's hard dependency was met in the form the plan allows: the
comparison runs on a posture-labeled baseline that explicitly declares
`[deployment].capacity = "public"`, collected by this milestone because the
existing qualification did not label its posture. What the plan's stop
conditions name was also reached: comparable representative hardware was not
available (the only Linux host was a virtualised guest), and the measurements
did not justify the change. Both point the same way, so no production change
is made and none is needed to record the outcome.

Two measured facts decide it.

First, the transport ceilings were never the binding constraint on the
measured workload. Client concurrency in these cells is a request
concurrency; the paced-stream fixture's own observed peak stayed at or below
34 active streams at any concurrency up to 1025, because the provider fan-in
is 32 upstream connections. That figure is the fixture's counter, not a
server-side connection count. No measurement reached a transport ceiling: the one completed
cell at client concurrency 1025 served all 1,025 requests with HTTP `200`
(`transport_ceiling_status_counts` is `{"200": 1025}`), no cell at any
concurrency records a client-side status other than `200`, and the
pre-authentication probe never brought the server to its connection budget.
The transport refused nothing, so a ceiling raise addresses a limit the
measurements never reach.

Second, the runtime-flavour candidate produced no consistent difference. It
was slightly better on latency and slightly worse on throughput at
concurrency 64, a wash on latency and worse on throughput at 256, and worse
on the latency percentiles with fewer passing repetitions at 1024. The
differences sit inside the run-to-run spread of the cells.

The pre-authentication probes supply the cost side of the same conclusion.
With 1,200 unauthenticated connections offered to the shipped-1,024 build,
the server held about 570 of them and closed every one of those at about
fifteen seconds with EOF and no response bytes; the remaining 630 stayed
open on the client side, and no connection received an HTTP status. The
server's held-connection count never reached its 1,024 connection budget,
so the ceiling's exhaustion path was not exercised either. The 4,096-ceiling
builds behaved the same way with proportionally more held connections and
roughly twice the resident memory, for no measured workload benefit.

The production implementation that was prototyped during the milestone was
reverted in full. `rust/src/deployment.rs` holds no serving-capacity
projection, `rust/src/main.rs` builds the `current_thread` runtime again,
`rust/src/server/mod.rs` sets 1,024 connections and 1,024 in-flight requests
again, and the M009 tests are gone. The decision is recorded in ADR-0040.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The baseline explicitly records `[deployment].capacity = "public"` rather than inferring it from the exposure profile | `artifacts/qualification/deployment-capacity-m009/grid/*.json`, field `environment.declared_capacity_posture`; `scripts/qualification_sbc.py` (`_declared_capacity_posture`) | partial | The fixture declares the posture and the runner records it after it renders the fixture, so 69 of the 108 retained JSON reports carry it. The 39 that do not are the 11 failed grid cells, 9 `diag` reports, 4 `attribution` reports, 3 `preauth` probes, 10 `discarded` reports, and 2 failed baseline cells; the runner writes the field on the completed report path only, and no retained report may be rewritten to carry it. |
| Baseline and candidate share host, declared posture, workload, provider topology, storage, and measurement procedure | `artifacts/qualification/deployment-capacity-m009/README.md`; `physical-attestation.md`; the `*.monitor.txt` transcripts | pass | One guest, one fixture, one paced-stream profile, one 32-connection provider fan-in, one NVMe database, one procedure. The cells of a pair were interleaved with alternating order so host drift hit both arms; guest CPU steal was 0 in every cell. |
| Finite and open-stream results are reported separately | The reports' `benchmark.runs.concurrent_native_responses_streaming` and `benchmark.runs.concurrent_native_responses_finite` entries | pass | The two run kinds are separate entries in every report, and this record quotes them separately. |
| Measure 64, 256, and 1,024 simultaneously open streams plus a bounded cell above the current ceiling | `artifacts/qualification/deployment-capacity-m009/grid/` | partial | The grid measures concurrent client requests at 64, 256, and 1024 with three repetitions each, plus 1025 as the bounded cell above the shipped in-flight ceiling, and it records the paced-stream fixture's own observed peak of active streams. No cell measured the server's simultaneously open streams, so the requirement as written is covered only in part. |
| Repeat the M008 protocol and keep the local/inherit controls | `grid/local-ctl-rt0-c1024-c16-r*.json`, `grid/local-cand-rt4-c4096-c16-r*.json`, `baseline/control-local-finite-c16-r*.json` | partial | The local-posture finite control is unchanged by the candidates: median 822 req/s (control), 810 req/s (candidate C), 812 req/s (shipped baseline). All six local cells report `concurrent_native_responses_streaming` as `not-measured`, because the paced-stream profile is opt-in and the local cells ran without it, so only the finite control ran at concurrency 16. |
| Record failed or unreachable cells as such; no incomplete cell is called a pass | `grid/ctl-rt0-c1024-c1024-r1.json`, `grid/cand-rt4-c1024-c1024-r1.json`, `grid/*-c1025-*.json`, `diag/` | pass | 11 of the 33 grid cells failed the runner's convergence check; every one is recorded as `fail` with its reason and none is counted as a pass. |
| Attribute a failure rather than leave it floating between the arms | `artifacts/qualification/deployment-capacity-m009/attribution/` | pass | A pristine build of repository baseline `203ec895`, measured on the same host with the same procedure, fails 3 of 3 cells at concurrency 1024 and the 1025 cell, and passes the concurrency-256 cell with no pending request. The failure is a property of the shipped baseline at the top of the measured range, not of any candidate and not of this milestone's work. |
| Inspect the SQLite gate and CPU before attributing a bottleneck | The reports' `resource_samples` and `repeated_run_stability`; the `*.monitor.txt` transcripts | pass | The fixture's observed stream peak stayed at or below 34 against a 32-connection provider fan-in, and the single SQLite gate, the streaming bridge, and the routing lock were untouched, so the constraint is identified rather than guessed. |
| Record the actual transport and application outcomes at and beyond the observed ceiling, including the producing layer, and do not assume a status code | `artifacts/qualification/deployment-capacity-m009/preauth/preauth3-*.json` and their `*.txt` startup transcripts | partial | The probe's actual outcome is recorded without assuming a status: 570 of 1,200 unauthenticated connections were closed by the server with EOF and **zero** response bytes, 630 stayed open on the client side, and no connection received a status. The server's held-connection count never reached the 1,024 connection budget, so the at-ceiling outcome was not reached and is not observed here; the ceiling-exhaustion path stays where it is, in the pinned upstream server's accept loop, and is unchanged by this milestone. |
| A separate accepted implementation decision exists before any production change | `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` | pass | Accepted. It records the no-go and keeps the shipped runtime and ceilings. |
| Document the exact candidate limits, worker count, prototype revision, and benchmark protocol — chosen from the experiment, not written into the plan | `artifacts/qualification/deployment-capacity-m009/binaries.sha256`; `README.md` | pass | The candidates were four worker threads and 4,096 ceilings, compiled into each binary and verified per cell from the server's own startup line and thread count. The plan states no candidate number. |
| A production runtime or ceiling change ships only when the evidence supports it | ADR-0040; Section 3 | pass | The evidence did not support it, so nothing shipped. The plan's §14 stop condition and §13 acceptance both require exactly this. |
| The candidate is isolated from shipped and default artifacts and is never deployed | `binaries.sha256`; Section 3 | pass | Every candidate binary is disposable, lives outside the repository, and is referenced by no runtime path. |
| The single SQLite gate, the streaming mpsc bridge, the routing selection lock, the durable budget, and the generation/lease semantics are unchanged | Section 5; `rust/src/` diff against `203ec895` | pass | No production file carries a change from this milestone. |
| `local` and `inherit` keep their runtime flavour, transport limits, and operator behaviour | Section 5 | pass | The runtime is `current_thread` and the ceilings are 1,024/1,024 for every posture. |
| No new configuration leaf and no second configuration authority | Section 7 | pass | `deployment.capacity` keeps its vocabulary and its restart-required classification; nothing else was added. |
| `public-deployment` M008 closes with the paced-stream baseline and representative hardware | `plans/closure/public-deployment/008-status.md` | partial | M009 collected its own posture-labeled paced-stream baseline, which §2 allows when the existing qualification does not label its posture. M008's own record stays `blocked` because its package D requires the reference bare-metal host. The comparison is therefore qualified as a virtualised-host measurement. |
| The plan's §14 stop conditions | Section 10 | pass | "Measurements fail to justify the change" and "comparable representative hardware is unavailable" both hold; the milestone records the negative outcome and stops. |

## 3. Production implementation evidence

Nothing from this milestone is in production, and the record states that
rather than approximating it.

- `rust/src/deployment.rs` carries no serving-capacity projection. The
  `ServingRuntime`, `ServingCapacity`, `LOCAL_SERVING_CAPACITY`,
  `PUBLIC_SERVING_CAPACITY`, and `serving_capacity()` items that the
  milestone prototyped were removed; M008's declared-capacity scenario
  projection remains.
- `rust/src/main.rs` builds Tokio's `current_thread` runtime again, and
  `rust/Cargo.toml` carries no `rt-multi-thread` feature again.
- `rust/src/server/mod.rs::eggserve_runtime_config` sets
  `.max_connections(1024)` and `.max_in_flight_requests(1024)` again, and the
  `ServerState.serving_capacity` field and its accessor are gone.
- `rust/src/runtime.rs` carries no runtime selection, no `run_with_config`,
  and no serving-capacity line; `rust/src/lib.rs` restores the original
  `run`.
- The M009 tests are removed: the serving-capacity projection test, the two
  serving-capacity `check-config` tests in `rust/tests/capacity_posture.rs`,
  and the two transport-ceiling tests in `rust/tests/server_transport.rs`.
- The candidate binaries are disposable. Four candidate binaries and one
  control binary were built outside the repository, cross-compiled for
  `aarch64-unknown-linux-gnu`, and are referenced by no runtime path.
  Their identities are in `binaries.sha256`.
- What survives is tooling only: the declared-public benchmark fixture, the
  runner's `environment.declared_capacity_posture` record, and four tooling
  tests. `scripts/` and `tests/tooling/` are never a runtime fallback, and
  this tooling changes no runtime behaviour.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check
uv sync --locked
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

### Results

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --workspace --all-targets -- -D warnings` — passed.
- `cargo check --workspace --all-targets --no-default-features` — passed.
- `cargo clippy --workspace --all-targets --no-default-features -- -D warnings`
  — passed.
- `cargo test --workspace --all-targets -- --test-threads=1` — passed; 128 test
  targets, 2,010 tests passed, 0 failed, 2 ignored.
- `cargo test --workspace --all-targets --no-default-features -- --test-threads=1`
  — passed; 128 test targets, 2,011 tests passed, 0 failed, 2 ignored.

- `cargo test --test server_transport -- --test-threads=1` — passed; 19 tests.
- `cargo test --test capacity_posture -- --test-threads=1` — passed; 9 tests.
- `cargo deny check` — bans, licences, and sources pass; the advisories check
  **fails** on three advisories against `lettre 0.11.24` (RUSTSEC-2026-0665,
  RUSTSEC-2026-0666, and the `wasm32` MIME-boundary advisory).
  `rust/Cargo.toml` and `rust/Cargo.lock` are unchanged from the repository
  baseline by this change set, so the failure is pre-existing and is not
  caused by this milestone. The plan requires `cargo deny` only for a Cargo
  feature or dependency change, and the reverted milestone left none.
- `uv sync --locked` — passed; 9 packages checked.
- `uv run ruff format --check scripts/ tests/tooling/` — passed; 116 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/` — passed.
- `uv run pyright scripts/` — passed; 0 errors, 0 warnings.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` — 567 passed and 1
  skipped. The run made before this change set was committed deselected one
  guard,
  `tests/tooling/test_artifact_hygiene.py::test_retained_qualification_evidence_is_tracked`,
  which requires every allow-listed retained-evidence directory to hold a
  git-tracked path. The `artifacts/qualification/deployment-capacity-m009/`
  tree is tracked by `919efca1`, so the guard now passes with the rest of
  the suite, including the closure-record, milestone-identifier, plan-status,
  and deployment-capacity-resolution guards that cover the records written
  here.

- `uv run python scripts/validate_release_docs.py` — passed; 7 documents
  checked, status `pass`.
- `uv run python scripts/validate_runtime_package_boundary.py` — passed;
  status `pass`.
- `git diff --check` — passed; no output.

### Measurement commands

The measurement ran on the Linux guest described in
`artifacts/qualification/deployment-capacity-m009/physical-attestation.md`.
One cell was:

```bash
ulimit -n 65535
export TMPDIR=/var/tmp/eg-m009/db/tmp
cd /var/tmp/eg-m009/repo
python3 scripts/qualification_sbc.py --target-class ordinary-server \
  --binary /var/tmp/eg-m009/bin/eggpool-ctl-rt0-c1024 \
  --config-fixture tests/tooling/fixtures/qualification/sbc-benchmark-public.toml \
  --benchmark-samples 30 --provider-latency-profile paced-stream \
  --concurrency-workers 1024 --concurrency-requests 1024 \
  --benchmark-principals 5 --timeout 1800 \
  --output /var/tmp/eg-m009/reports-cand/ctl-rt0-c1024-c1024-r2.json
```

The raw reports, the monitor transcripts, the pre-authentication probes, and
the attribution cells are retained under
`artifacts/qualification/deployment-capacity-m009/`.

## 5. Invariant review

- `local` and `inherit` keep the shipped runtime flavour and transport
  limits. Evidence: `rust/src/main.rs` builds `current_thread`,
  `rust/src/server/mod.rs` sets 1,024/1,024, and no posture resolves a
  serving capacity.
- The single SQLite gate, the streaming mpsc bridge, the routing selection
  lock, the durable budget, and the generation/lease semantics are
  unchanged. Evidence: no production file carries a change from this
  milestone.
- No new configuration leaf, no multi-node model, and no second
  configuration authority. Evidence: Section 7.
- No measured SLA is claimed and no public serving envelope is published.
  Evidence: ADR-0040 and Section 9.
- Credentials, prompts, bodies, and upstream URLs stay out of persistence,
  logs, and diagnostics. Evidence: the retained reports carry the runner's
  own bounded facts; a scan of the retained evidence for credential shapes,
  bearer tokens, and host paths found none.
- Authentication, connection admission, the body budget, and the rate
  budgets remain separate boundaries. Evidence: the pre-authentication probe
  measures the transport layer only, and the application layer was never
  changed.
- `deployment.capacity` keeps its restart-required classification in
  `rust/src/config_reload_policy.rs`.

## 6. Failure and recovery review

- **The runner's convergence check.** At client concurrency 1024 and 1025,
  a small number of admitted requests remained `pending` with an active
  reservation after the run, and the runner reported the cell as a failure.
  The failure is identical across every arm and survives the runner's
  3.0-second stabilization window (`diag/`, ten cells). The `-stab30-` cell
  names state the window the diagnostic intended to test; the runner never
  applied 30 seconds, and the retained `diag` reports record no duration. It reproduces with a pristine
  build of repository baseline `203ec895` measured on the same host with the
  same procedure: 3 of 3 cells at concurrency 1024 and the concurrency-1025
  cell failed there, while the concurrency-256 cell passed with no pending
  request (`attribution/`). So the failure belongs to the shipped baseline at
  the top of the measured range, not to any candidate and not to this
  milestone's work. Its cause is still unattributed. M009 does not change
  durable budget or generation-lease semantics, so the finding is recorded in
  Section 10 rather than fixed.
- **The first candidate grid was invalid.** The first prototype delivered its
  knobs through environment variables read inside the server process, and
  the runner's server environment is closed, so the knobs never reached the
  spawned server: every cell in that grid measured the shipped constants.
  The grid was rebuilt with compile-time constants and re-run. The
  discarded cells are retained under `discarded/` and are not evidence.
- **The first pre-authentication probe failed in its own accounting.** Its
  classification step ended in a Python traceback, so the saved output
  held no measurement. The probe was corrected, re-run, and the corrected
  runs are retained under `preauth/`.
- No reload, generation, lease, shutdown, or recovery path was touched,
  because no runtime behaviour changed. The instance's existing shutdown,
  generation-retirement, and cancellation semantics are the shipped ones.

## 7. Migration and compatibility review

- No schema and no migration.
- No configuration leaf and no configuration behaviour change.
  `deployment.capacity` keeps its three-valued vocabulary, its precedence
  authority, and its restart-required classification.
- No CLI, exit-code, or startup-output change. `eggpool check-config` and
  the serving process print what they printed before this milestone.
- The tooling change is developer-facing only: the fixture, the runner's
  posture record, and the tooling tests are not part of any shipped
  artifact, install, or release path.

## 8. Security review

- The candidate binaries are not shipped, not installed, and not reachable
  from any runtime path.
- The pre-authentication probes measured the transport layer below
  authentication, with no credential in any probe: the outcome under test
  is the transport's own connection handling, not an application answer. No
  connection received an HTTP status, and the transport's behaviour is
  unchanged by this milestone.
- This decision keeps the shipped ceiling, so the measured pre-
  authentication exposure does not grow. A higher ceiling would have
  admitted proportionally more unauthenticated connections and held them
  at roughly twice the resident memory.
- The retained evidence is secret-free: it holds the runner's own bounded
  facts, no credential, no prompt, no body, and no upstream URL.
- The tooling reads the operator's fixture and the runner's own report only.

## 9. Documentation and operations

- No operator documentation changed, because no operator-visible behaviour
  changed. `docs/deployment.md`, `architecture/`, and `CHANGELOG.md` carry no
  M009 entry, which is what the plan's §12 requires: update them only for
  the verified shipped result, and there is none.
- No diagnostic, console page, startup notice, or recovery instruction
  changed.
- The retained evidence under `artifacts/qualification/deployment-capacity-m009/`
  is the operator- and reviewer-facing record of the comparison, and
  `README.md` in that directory is its index.
- The one operational fact worth carrying forward is the constraint itself:
  a declared public instance is bounded by its provider fan-in under this
  workload, not by the transport ceiling. An operator who needs more
  concurrent streams must change the provider's connection budget or the
  provider topology.
- ADR-0040's Context paragraph describes a 2x2 factorial with three
  repetitions per cell and calls the deciding figure the server's observed
  open streams. That description is superseded as a factual matter by this
  record's corrected §2 and §10: the grid ran two arms at 64, 256, and 1024,
  the two 4096 arms only at 1025, and six local cells at concurrency 16; the
  deciding figure is the paced-stream fixture's counter. Accepted ADRs are
  immutable, so the erratum is recorded here and in the roadmap, and
  ADR-0040's Decision is unchanged.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| High — rejected candidate result, not a current production defect | The four-thread worker pool did not improve the measured envelope: it was within run-to-run spread at concurrency 64, worse on throughput at 256, and worse on the latency percentiles with fewer passing repetitions at 1024. | The candidate cannot be shipped, and no candidate may be presented as an improvement. | Resolved: ADR-0040 rejects the candidate; any future candidate must repeat the paired comparison under the same conditions, and no candidate may be presented as an improvement. |
| Medium | The measurement host was a virtualised Linux guest, not the reference bare-metal host recorded in `plans/closure/on-prem-concurrency-performance/002-status.md`. | Every figure in the retained evidence is qualified as a virtualised-host measurement, and no public serving envelope may be published from it. | Re-run the paired comparison on representative hardware before any future runtime or ceiling change is considered, and keep the fan-in recorded. |
| Medium | At client concurrency 1024 and 1025 the runner's convergence check failed: a bounded number of admitted requests (1 to 104 of 1,025) remained `pending` with an active reservation. The failure affects every arm equally, survives the runner's 3.0-second stabilization window (the retained `diag` reports record no duration), and reproduces with a pristine build of repository baseline `203ec895` (3 of 3 cells at concurrency 1024 and the concurrency-1025 cell failed there; the concurrency-256 cell passed with no pending request). | The two highest-concurrency cells cannot be read as passes, and the cause is unattributed. No shipped capability depends on it, because this milestone changed nothing. | Attribute the failure to a layer and to the request-lifecycle owners, then register a milestone under the owning roadmap. This record registers no corrective plan of its own. |
| Medium | `public-deployment` M008 remains `blocked` on representative hardware. | The paced-stream public-profile matrix is still not published, so the instance still has no documented public envelope. | Close `plans/closure/public-deployment/008-status.md` on representative hardware. This milestone's evidence does not close it. |
| Low | The comparison tooling cannot drive a real comparison without a Linux host and a released binary, so it is exercised only by the tooling tests here. | The tooling is prepared but rarely run. | Run it on the hardware M008 package D uses when that milestone runs. |

No critical finding is open, and no corrective plan is registered by this
record.

## 11. Roadmap disposition

Closed with a negative outcome. The deployment-capacity roadmap records M009
as closed and points at this record; the milestone's exit conditions are
met, because a reproducible qualified comparison, an explicit go/no-go, and
an accepted implementation decision all exist, and nothing shipped. The
roadmap's rule that a negative outcome must not be represented as a shipped
capability is honoured: no capacity posture projects a serving capacity, no
runtime flavour is posture-selected, and no ceiling is posture-selected.

The milestone's dependency edge on `public-deployment` M008 is recorded as
partially discharged: M009 collected its own posture-labeled paced-stream
baseline, as §2 allows, and M008 stays blocked on representative hardware
for its own package D. Nothing in this closure unblocks M006 or M008.

The evidence claims this record can correct from its own reports are
corrected in place: the deciding figure is the paced-stream fixture's
counter, the local paced-stream controls are `not-measured`, the
stabilization window the runner used is 3.0 seconds, and the posture is
recorded on the completed report path. The six local paced-stream controls
stay `not-measured` until they run on representative hardware; that re-run
is future evidence and is not registered by this record.

## 12. Registry updates

`plans/registry.md` records deployment-capacity M009 as closed with this
record's outcome and its evidence path, the deployment-capacity roadmap's
milestone status table records M009 as closed with the same disposition, and
the source plan's status line records the closed negative outcome. ADR-0040
is registered as an accepted decision. No closed milestone is reopened and no
accepted ADR is changed.