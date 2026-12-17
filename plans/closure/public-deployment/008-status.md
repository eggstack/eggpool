# Public Deployment Milestone 008 — Closure Status

Status: blocked

Source implementation plan:

- plans/implementation/public-deployment/008-public-profile-scale-qualification.md

Source subsystem roadmap:

- plans/subsystems/public-deployment-roadmap.md#milestone-8--public-profile-scale-qualification

Repository baseline reviewed: 4d7c41dc184c on branch feat/routing-exposure-provider-family-correction. The M008 implementation is a separate change set on the same branch; the other concurrent changes on that branch were not part of this closure scope.

Implementation commits or pull requests:

- `a53dcad3e550c58482745428b9ae5a22c4f757e0` — the M008 qualification harness work packages A through C: the bounded worker ceiling, the opt-in paced-stream profile, and the concurrent native Responses streaming run.

## 1. Executive finding

Work packages A–C are implemented in the qualification harness and have local tooling-test evidence. Package E’s exact fact-safe documentation delta is recorded in section 9a, but the measured envelope and ceiling behaviour cannot be published until package D produces the required raw hardware evidence. Package D was not run: this host is macOS, and the qualification path requires Linux for an ordinary-server measurement. No workstation result is substituted for hardware evidence.

M008 remains blocked. This record does not claim that any public profile carried a measured scale, that a ceiling response was observed, or that the prior 16-stream result has been superseded. The source plan’s Status line was already blocked and is unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Bounded worker ceiling with unchanged defaults | scripts/qualification_sbc.py; tests/tooling/test_qualification_sbc.py::test_m008_worker_ceiling_is_bounded_and_defaults_stay_unchanged | pass | Maximum is 1,025; defaults remain 4 workers and 32 requests. The bound allows an explicit probe one above the 1,024 transport target. |
| Opt-in paced streaming fixture and bounded integer timing facts | tests/tooling/test_qualification_sbc.py::test_m008_paced_stream_has_no_length_and_exposes_bounded_integer_facts; test_m008_paced_stream_facts_evict_at_existing_diagnostic_capacity | pass | The paced mode is opt-in; finite/default behavior remains unchanged. Facts are bounded and integer-only. |
| Existing finite Responses bytes and run-key meaning preserved | tests/tooling/test_qualification_sbc.py::test_m008_paced_profile_keeps_finite_responses_bytes_unchanged; selected ordinary-server qualification tests | pass | The finite key remains concurrent_native_responses_finite; streaming is additive. |
| Concurrent open streams report completion and require client terminal evidence | tests/tooling/test_qualification_sbc.py::test_m008_concurrent_open_stream_batch_counts_terminal_evidence; test_m008_open_stream_missing_terminal_marker_fails_cell | pass | Completion uses finished client work and the fixture’s settled-count boundary, not a fixed delay. Missing terminal evidence fails the cell. |
| Unreachable open-stream work is not reported as measured | tests/tooling/test_qualification_sbc.py::test_m008_unreachable_open_stream_batch_is_not_measured_with_reason | pass | The simulated unreachable case reports not-measured with a reason. This is not a hardware-scale result. |
| Per-profile matrix at 1/2/4/8/16/64/256/1,024 streams, three fresh-root repetitions, and fixture-headroom controls | No Linux hardware run or matrix artifacts | not run | Package D is hardware-gated. No profile is inferred from another. |
| Observed response at and beyond max_connections/max_in_flight_requests | No measurement run | not run | Status code and client-visible behavior remain unknown here; no ceiling claim is made. |
| Operator-facing per-profile envelope | Exact documentation delta specified in section 9a; raw measurements unavailable | partial | Package E’s fact-safe content is specified, but its measured values and the guide edit are deferred to package D and outside this file scope. |
| Required local tooling gates | Commands and results in section 4 | pass, scoped | Ruff formatting/check, Pyright, and the three selected qualification modules passed. The full §11 matrix was not run. |

## 3. Production implementation evidence

- scripts/qualification_sbc.py: the worker ceiling is 1,025 while the defaults remain 4 workers and 32 requests. The paced-stream profile is opt-in and remains distinct from the default instant profile. Its response uses connection-close framing without Content-Length, retains bounded integer timing facts, and provides the concurrent native Responses streaming run alongside the unchanged finite run key.
- Concurrent completion is based on finished client futures and the loopback fixture’s observable settled-count boundary. Terminal evidence is required per stream; no fixed sleep is used as a completion condition.
- tests/tooling/test_qualification_sbc.py: added/extended coverage for the bound, paced stream timing and retention, finite-response compatibility, concurrent completion, missing terminal markers, and unreachable fixture work.
- No runtime source, dependency, schema, migration, or operator configuration was changed. No M008 hardware reports were produced.
- Package E’s pending documentation content is described in section 9a. No shared documentation file was edited under the assigned scope.

## 4. Verification executed

### Commands run

~~~bash
uv run ruff format scripts/qualification_sbc.py tests/tooling/test_qualification_sbc.py
uv run pytest tests/tooling/test_qualification_sbc.py -q --tb=short
uv run ruff check --fix tests/tooling/test_qualification_sbc.py
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/test_qualification_sbc.py tests/tooling/test_qualification_ordinary_server.py tests/tooling/test_qualification_stability.py -q --tb=short
git status --short
git rev-parse --short=12 HEAD && git branch --show-current
~~~

### Results

- uv run ruff format scripts/qualification_sbc.py tests/tooling/test_qualification_sbc.py — exit 0; two files reformatted.
- First uv run pytest tests/tooling/test_qualification_sbc.py -q --tb=short — 1 failed, 50 passed; the failure was NameError: _http is not defined. After adding the missing import, the same command passed: 51 passed in 4.28s.
- An initial uv run ruff check scripts/ tests/tooling/ found E501 at scripts/qualification_sbc.py:2942 and I001 in the test imports. Both were fixed. uv run ruff check --fix tests/tooling/test_qualification_sbc.py exited 0 and reported one error fixed, none remaining.
- Final uv run ruff format --check scripts/ tests/tooling/ — 90 files already formatted.
- Final uv run ruff check scripts/ tests/tooling/ — all checks passed.
- Final uv run pyright scripts/ — 0 errors, 0 warnings, 0 informations.
- Final selected qualification test command — 61 passed in 10.60s.
- git status --short exited 0 and showed other concurrent worktree modifications; those files were not changed by this task. git rev-parse --short=12 HEAD && git branch --show-current returned 4d7c41dc184c and feat/routing-exposure-provider-family-correction.
### Full-matrix results (parent session)

The full matrix below was run by the parent session on the final worktree,
with no EggPool instance listening. It is a compile, lint and test gate over
the whole tree; it is not evidence about operator payment behaviour.

#### Commands run

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
~~~

#### Results

- `cargo fmt --all -- --check`: exit 0.
- Strict workspace Clippy, default features: exit 0.
- Strict workspace Clippy, `--no-default-features`: exit 0.
- Workspace `cargo check --no-default-features`: exit 0.
- Full serial workspace suite (`--no-fail-fast -- --test-threads=1`): exit 0; 109 test-result lines; 1661 passed, 0 failed, 2 ignored.
- Tooling suite (`uv run pytest tests/tooling/ -q --tb=short`): exit 0; 384 passed, 1 skipped.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0; 91 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: exit 0; All checks passed!
- `uv run pyright scripts/`: exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run python scripts/validate_release_docs.py`: exit 0; `{"docs_checked": 7, "production_release": "published 0.8.3", "python_reference": "historical external artifacts", "status": "pass", "targets": ["linux-aarch64","linux-x86_64","macos-arm64"], "version": "0.8.3"}`.

- Not run: package D’s Linux hardware matrix, hosted CI, and any runtime profile/ceiling measurement. No public-profile envelope is claimed, and no Rust test result is presented as a scale measurement.

## 5. Invariant review

- The qualification runner remains tooling-only, loopback-only, and aggregate-only; no real provider or outbound network is involved.
- The paced profile is default-off. Existing instant and mixed finite/sequential behavior and the finite concurrent report key keep their existing meaning.
- Timing facts remain bounded integer facts. Completion is based on observable client and fixture counts rather than elapsed fixed waits.
- Measurements are not inferred or presented as guarantees. No local workstation result is used as a profile envelope.
- No runtime, request-path, SQLite gate, streaming bridge, current_thread runtime, or routing selection behavior was changed.

## 6. Failure and recovery review

The new tests cover missing terminal evidence and unreachable fixture work: the former fails the cell; the latter is not-measured with a reason. They do not establish behavior under actual operating-system socket/thread limits or at the EggPool transport ceiling. No runtime cancellation, restart, database recovery, or saturation behavior was changed or measured in this scope. Package D must retain each cell’s timeout and fixture-headroom results and reject fixture-bound evidence.

## 7. Migration and compatibility review

No migration, schema change, dependency change, or runtime compatibility change was made. The new streaming report key is additive; the finite run key, its schema, and its meaning are preserved. The default concurrency and instant latency profile remain unchanged.

## 8. Security review

The runner uses the loopback fixture and emits bounded aggregate facts only. No prompt, body, header, token, endpoint, credential, or raw request is included in the new timing facts or this record. Package D artifacts must receive the plan’s secret-free artifact review before any envelope is published. No scale artifacts were generated here.

## 9. Documentation and operations

The current guide’s ordinary-server sizing subsection is docs/deployment.md:1027-1058. Its recorded baseline is the synthetic Linux i9-9900K host and at most 16 concurrent streams. The guide was not edited because shared documentation is outside this assignment’s file scope and because the M008 per-profile measurements are unavailable.

### 9a. Documentation deltas

Required future delta to docs/deployment.md: under “Ordinary-server team sizing evidence” (currently at docs/deployment.md:1027), add a “Public-profile open-stream scale evidence (M008)” subsection. It must include a per-profile table for local, public-invited, and public-paid; name the measured hardware, OS/kernel, runtime revision and binary digest; state the matrix and repetitions; report the observed plateau and maximum open-stream count actually held; include the paced latency shape, latency/error shape and client-visible status at the transport ceiling; and include the fixture-headroom result for every reported cell. Any inaccessible profile or scale cell must be explicitly marked not measured with its reason, not copied from another profile or host. State that the values are measurements on named hardware, not guarantees, and that the recorded 16-stream result remains local’s current answer until qualifying evidence supersedes it. Do not add numbers until they trace to raw reports.

No docs/raspberry-pi.md delta is needed: package D is an ordinary Linux server measurement, and no Pi-class run is part of this evidence. No CHANGELOG.md delta is needed because the change is confined to the qualification harness/tests and introduces no operator-visible runtime behavior. No architecture/ delta is needed because runtime ownership and behavior did not change; a runtime change would require separate scope and qualification.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | Package D’s Linux hardware matrix was not run on this macOS host. | No M008 per-profile scale envelope or observed ceiling response can be claimed; the prior 16-stream local result remains the only recorded envelope. | Run the complete matrix on qualifying Linux hardware, capture all raw reports, manifest, summary, host/runtime/binary metadata, per-cell fixture-headroom controls, and the observed ceiling response. Keep inaccessible cells explicitly not-measured. |
| medium | Package E’s data-dependent deployment-guide amendment is not applied. | Operators do not yet have a measured M008 public-profile envelope in docs/deployment.md. | After package D passes, apply only the section 9a delta and verify every number against the raw reports; run the relevant release-document validation when documentation ownership is assigned. |
| low | The source implementation plan’s `Status: blocked` line was already blocked and remains unchanged; the parent session reconciled the registry’s M008 row and the roadmap’s milestone-8 status cell in the same change set. | The registry/roadmap reconciliation gap is discharged, but M008 remains blocked on the hardware gate. | Keep M008 blocked until package D’s Linux hardware matrix exists; do not promote the milestone before that evidence is available. |

Future package D profile and command (not run): use an ordinary Linux x86_64 server comparable to the reference host: Intel i9-9900K, 16 logical CPUs, 15.5 GiB RAM, Samsung 980 NVMe, with filesystem, OS/kernel, virtualization, and current load recorded. Prefer the same host; if hardware differs, provide a comparable control before publishing a comparison. Run one condition per invocation, with a fresh root, three repetitions, and a profile-specific valid configuration. The reference volume is 1,000 requests per cell; derive any remaining flags and the exact fixture from the current --help and plan §7-D.

~~~bash
uv run python scripts/qualification_sbc.py \
  --target-class ordinary-server \
  --binary rust/target/release/eggpool \
  --config-fixture <profile-specific-valid-config.toml> \
  --benchmark-samples <n> \
  --provider-latency-profile paced-stream \
  --concurrency-workers <1|2|4|8|16|64|256|1024> \
  --concurrency-requests 1000 \
  --benchmark-principals <n> \
  --output <public-deployment-cell-report>
~~~

The exact per-cell output path is named in
`plans/implementation/public-deployment/008-public-profile-scale-qualification.md`
§7-D. This record does not restate it as a local path because package D was not
run, so no such report exists on disk and a cited path would dangle.

Run separate cells for local, public-invited, and public-paid where each is reachable. For every condition, retain three fresh-root raw reports plus the manifest and summary, hardware/runtime revision and binary digest, fixture-headroom evidence, and ceiling status/client-visible behavior. If a profile or cell is unreachable, record the specific reason; never extrapolate, average across hosts, or present fixture-saturated data as runtime capacity.

## 11. Roadmap disposition

M008 is blocked on its operational hardware dependency. Packages A–C are implemented and locally validated; the package E documentation delta is specified, but its measured content awaits D. Do not promote the milestone, claim a public-profile envelope, or state the ceiling response until the required Linux matrix and evidence are available.

## 12. Registry updates

This closure record made no registry or roadmap edit; those files are owned by the parent session. In the same change set, the parent session reconciled the registry’s M008 row and the roadmap’s milestone-8 status cell. The source implementation plan still reads `Status: blocked`, and that line was left unchanged. M008 remains blocked until package D’s Linux hardware matrix exists.
