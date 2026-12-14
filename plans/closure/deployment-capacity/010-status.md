# Deployment Capacity Milestone 010 — Closure Status

Status: closed

The implementation is committed as `8116ab1b`. No CI run has been made, so
every result below is a local run rather than CI truth.

Source implementation plan:

- `plans/implementation/deployment-capacity/010-m009-evidence-claims-and-record-corrections.md`

Corrected milestones:

- `plans/implementation/deployment-capacity/009-evidence-gated-public-serving-concurrency.md`
- `plans/implementation/deployment-capacity/008-declared-envelope-concurrency-diagnostics.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-10--m009-evidence-claims-and-record-corrections`

Repository baseline reviewed: `294c8008` on branch
`feat/routing-exposure-provider-family-correction`, schema head v86.

Implementation commits or pull requests:

- `8116ab1b` — the milestone's only commit. It carries the runner's
  `--stabilization-seconds` flag with the stamped window and the failed-cell
  posture, the Rust serving-process test, the three tooling guards, the eight
  corrections in the M009 record, its evidence index, the M008 record's two
  citations and its startup-indent sentence, and `docs/deployment.md`. No
  production behavior changed.
- The commit that carries this record also carries the roadmap row and the
  registry rows.

## 1. Executive finding

The eight defects the 2026-12-13 review found are corrected, and the
runner can now record the facts two of the record's claims needed.

The M009 record states the paced-stream fixture's counter rather than the
server's, grades the simultaneous-open-stream requirement and the local
paced-stream controls `partial` instead of `pass`, states the 3.0-second
window the runner used rather than 30 seconds, states that 39 of the 108
retained files carry no posture rather than that every report does, and
leaves the comparability claim to the evidence index, which now describes
the design that ran. The M008 record's two scenario citations name the two
tests they claim and the record is held to the citation guard, and
`docs/deployment.md` describes the startup indent the serving process
actually prints.

The runner offers `--stabilization-seconds` with its unchanged 3.0-second
default, stamps `repeated_run_stability.stabilization_seconds` on a
completed benchmark report, and records the window and
`environment.declared_capacity_posture` on a failed cell. No request-path,
runtime, transport, storage, or configuration behavior changed: the only
Rust change is a test.

The M009 no-go stands unchanged. Nothing shipped, the prototyped
implementation stays reverted, ADR-0039's gate stands, and ADR-0040's
Decision is untouched; its Context paragraph is addressed by the erratum in
Section 9 rather than by editing the accepted record.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The runner offers the stabilization window with its unchanged default | `scripts/qualification_sbc.py` (`--stabilization-seconds`); `tests/tooling/test_qualification_sbc.py` | pass | The flag defaults to `STABILIZATION_SECONDS` (3.0), a supplied 12.5 reaches `run_qualification`, and zero is refused. |
| A completed benchmark report records the window it used | `scripts/qualification_sbc.py` (`repeated_run_stability`) | pass | The field is stamped where the benchmark stability summary is assembled from the run's own value; an ordinary report carries no stability summary and therefore no window. |
| A failed cell records the window and the declared posture | `scripts/qualification_sbc.py` (failure stub); `tests/tooling/test_qualification_sbc.py` | pass | A synthetic failure carries `environment.declared_capacity_posture = public` and `repeated_run_stability.stabilization_seconds = 7.5`. |
| The deciding metric's source is documented | `scripts/qualification_sbc.py` module docstring and the metric's comment | pass | Both state that `observed_peak_open_streams` is the fixture's paced counter, not a server-side connection count. |
| The M009 §1 sentence names the fixture's counter | `plans/closure/deployment-capacity/009-status.md:55` | pass | The sentence states the paced-stream fixture's own observed peak and that it is not a server-side count. |
| The M009 posture row is re-graded | `plans/closure/deployment-capacity/009-status.md:92` | pass | 69 of 108 files carry the field; the 39 without it are named by directory, and the runner writes it on the completed path only. |
| The M009 open-stream row is re-graded | `plans/closure/deployment-capacity/009-status.md:95` | pass | The row states concurrent client requests plus the fixture's observed stream peak, and that no server-side simultaneous-open-stream measurement was made. |
| The M009 local/inherit row is re-graded | `plans/closure/deployment-capacity/009-status.md:96` | pass | All six local cells report `not-measured`; only the finite control ran at concurrency 16. |
| The M009 window sentences state 3.0 seconds | `plans/closure/deployment-capacity/009-status.md:262`, `:347` | pass | Both name the runner's 3.0-second window, explain the `-stab30-` names, and state that no retained report records a duration. |
| The M009 high row's action leads `Resolved` | `plans/closure/deployment-capacity/009-status.md:345` | pass | The action starts `Resolved:` and restates what ADR-0040 settles. |
| The M009 §11 names the limitation without naming the corrective | `plans/closure/deployment-capacity/009-status.md` §11 | pass | The paragraph states the corrected claims and the six controls that stay `not-measured`; the claim guard asserts the plan is not named. |
| ADR-0040's Context is answered without editing the ADR | `plans/closure/deployment-capacity/009-status.md` §9; the roadmap's M009 resolution | pass | The erratum states the executed design and the fixture's counter; the ADR's Decision and its file are unchanged. |
| The evidence index describes the comparison that ran | `artifacts/qualification/deployment-capacity-m009/README.md` | pass | Two arms at 64, 256, and 1024; the 4096 arms only at 1025; no 1025 cell for the four-thread/1024 arm; six local cells at 16. |
| Every `attribution` row names its count and is not compared across counts | The index's attribution table | pass | Each row carries its workers and requests, and the text states the matrix is not a matched pair with the grid. |
| The M008 record's citations name the two tests | `plans/closure/deployment-capacity/008-status.md:50-51` | pass | `rust/src/deployment.rs:1082` and `:1104` hold the two named test functions; the capacity-posture citations are corrected too. |
| The M008 record is held to the citation guard | `tests/tooling/test_closure_record_citations.py` | pass | The record is in `CLOSURE_RECORDS`; its citations, shape, vocabulary, and closure claims all pass. |
| A resolvable but wrong citation is rejected | `tests/tooling/test_closure_record_citations.py` (`citation_anchor_problems`) | pass | Two symbol anchors fail a line that exists yet names another symbol; the old `:1066` is rejected by name. |
| A record-claim guard holds the corrected sentences | `tests/tooling/test_deployment_capacity_claims.py` | pass | Ten overstated phrases are absent and fifteen corrected claims are present across the record, the index, and the guide. |
| The startup sentence matches the runtime print | `docs/deployment.md:175`; `rust/tests/capacity_posture.rs`; `rust/src/runtime.rs:3720` | pass | The guide states the same two-space indent; a serving-process test asserts the printed line begins with two spaces. |
| The retained reports are unedited | `git status` for `artifacts/qualification/deployment-capacity-m009/` | pass | Only the tracked index `README.md` changed; no `.json`, `.monitor.txt`, or `.threads.txt` file was touched. |
| No production behavior changed | `git status` for `rust/src/` | pass | No production file changed; the only Rust change is `rust/tests/capacity_posture.rs`. |
| The full serial matrix passes | Section 4 | pass | 128 targets, 2,011 passed, 0 failed, 2 ignored, exit 0; both no-default checks pass. |

## 3. Production implementation evidence

Nothing in production changes. `rust/src/` carries no change at all: the
reverted M009 implementation stays absent, `rust/src/main.rs` still builds
the `current_thread` runtime, and `rust/src/server/mod.rs` still sets 1,024
connections and 1,024 in-flight requests.

### Correction record

| Correction | Before | After |
|---|---|---|
| The deciding metric | "the server's observed peak open streams never exceeded 34" (M009 §1, the index, the roadmap, and two registry rows) | The paced-stream fixture's own observed peak stayed at or below 34 active streams, and it is not a server-side connection count |
| The posture row | `pass`, "Every retained report records the declared posture as `public`" | `partial`: 69 of the 108 retained files carry it, and the 39 without it are the 11 failed grid cells, 9 `diag`, 4 `attribution`, 3 `preauth`, 10 `discarded`, and 2 failed baseline cells |
| The open-stream row | `pass`, "Concurrency 64, 256, and 1024 with three repetitions each, plus 1025" | `partial`: concurrent client requests at those cells plus the fixture's observed stream peak; no cell measured the server's simultaneously open streams |
| The local/inherit row | `pass`, "The local-posture finite control is unchanged by the candidates" | `partial`: the finite control is unchanged, and all six local cells report `concurrent_native_responses_streaming` as `not-measured` |
| The stabilization window | "survives a 30-second stabilization window" (M009 §6 and §10; the index twice) | The runner's 3.0-second window; the `-stab30-` names state what the diagnostic intended, no report records a duration, and the runner never applied 30 seconds |
| The comparability claim | "a 2x2 factorial over the two candidate dimensions, with three repetitions per cell" | The executed design: two arms at 64, 256, and 1024; the 4096 arms only at 1025; no 1025 cell for the four-thread/1024 arm; six local cells at 16; the `attribution` rows carry their own counts |
| The M008 operator sentence | "The same text appears at startup, without `check-config`'s two-space indent." | "The same text appears at startup, carrying the same two-space indent `check-config` prints." |
| The M008 citations | `rust/src/deployment.rs:1066`, `:1088`; `rust/tests/capacity_posture.rs:103`, `:122`, `:143` | `:1082`, `:1104` naming the two tests; `:101`, `:117`, `:136` for the three posture tests |

Two corrections outside the eight are recorded because the closure-claim
and evidence rules require them: the M009 §10 high row's required action
now leads `Resolved:`, and §11 states the evidence limitation while naming
no corrective plan.

## 4. Verification executed

All results below are local runs on this working tree at `294c8008` plus
the change set. No CI run was made.

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test capacity_posture -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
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
- `cargo clippy --workspace --all-targets -- -D warnings` — passed; no
  warning.
- `cargo check --workspace --all-targets --no-default-features` — passed.
- `cargo clippy --workspace --all-targets --no-default-features -- -D
  warnings` — passed; no warning.
- `cargo test --test capacity_posture -- --test-threads=1` — 10 passed, 0
  failed, including the new serving-process indent test.
- `cargo test --workspace --all-targets -- --test-threads=1` — exit 0; 128
  test targets, 2,011 passed, 0 failed, 2 ignored. The two ignored cases are
  the repository's pre-existing qualifications, not this milestone's. The
  count is one above the M009 closure's 2,010 because of the new posture
  test.
- `uv run ruff format --check scripts/ tests/tooling/` — passed; 117 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/` — passed.
- `uv run pyright scripts/` — passed; 0 errors, 0 warnings.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` — 576 passed, 1
  skipped, exit 0. The count is nine above the M009 closure's 567: the two
  runner tests, the two citation-guard tests, and five record-claim tests.
- `uv run python scripts/validate_release_docs.py` — passed; 7 documents,
  status `pass`.
- `uv run python scripts/validate_runtime_package_boundary.py` — passed;
  status `pass`.
- `git diff --check` — passed; no whitespace defect.

`cargo deny` was not run: `rust/Cargo.toml` and `rust/Cargo.lock` are
unchanged, and the plan requires it only for a Cargo change. The M009
closure's pre-existing advisories on `lettre 0.11.24` are untouched.

### Guard evidence

The citation guard's new anchors pass on the corrected M008 record, and its
self-test rejects the old citation by name:

```text
resolvable but wrong citation rejected: True
['rust/src/deployment.rs:1066: the line does not contain
 fn declared_public_scenario_uses_the_effective_global_rate_and_one_second']
```

The record-claim guard's own criteria were applied in process, without
editing any file: the corrected record, index, and guide report zero
overstated phrases and zero missing claims; re-inserting "the server's
observed peak open streams" into the record makes the same criteria reject
it; and the symbol anchors still pass on the corrected record.

## 5. Invariant review

- No production behavior changed. `rust/src/` carries no change; the runner
  is non-shipping tooling and changes no refusal, stop, or exit semantic.
  Evidence: `git status` and the diff scope.
- The M009 no-go stands. ADR-0040's Decision, ADR-0039's gate, and the
  record's `closed` disposition are unchanged; the record's corrected rows
  state `partial` where its evidence is partial and keep `closed`.
  Evidence: Section 2 and the record.
- Accepted ADRs are never rewritten. ADR-0040's Context erratum is carried
  by the M009 record's §9 and the roadmap. Evidence: the ADR file is
  unchanged in `git status`.
- The retained evidence tree is committed and its reports are immutable.
  The only evidence edit is the tracked index `README.md`; no report was
  edited. Evidence: `git status` for the evidence tree.
- A closure record may not cite a line inside `artifacts/`. The M009 record
  stays outside `CLOSURE_RECORDS` for that reason; its existing evidence
  references are directory-level and unchanged. Evidence: the citation
  guard's own rejection of an `artifacts/` path.
- The runner stays non-shipping, loopback-only, aggregate-only, and outside
  CI. The new flag has the constant's default, the window is stamped, and
  the failure stub carries no credential, body, prompt, or host path.
  Evidence: Section 2 and the runner tests.
- The fixture keeps its declared public posture, its two enabled accounts,
  its 32-connection provider fan-in, and its paced-stream profile.
  Evidence: the fixture is unchanged in `git status`.
- One status change per commit in `plans/registry.md`. The change set
  updates M010's row, the subsystem cell, and the two corrected M009
  sentences once; no other milestone moves. Evidence: the registry diff.

## 6. Failure and recovery review

The corrective adds no request path, task, state, or failure mode. The
runner change keeps its refusal, stop, and exit semantics: a refused cell
still fails, a non-converged cell still reports its reason, and the new flag
changes no decision. A failed cell now records the window it used and the
posture it ran under, so the stub is readable without a second run. A cell
that cannot be re-run stays `not-measured` and is named; production tooling
was not widened to make a measurement reachable. The guards are pure file
assertions and add no concurrency behavior. Rust tests run serially.

## 7. Migration and compatibility review

No migration, no schema change, no configuration leaf, no protocol change,
and no stored state. The report schema gains one optional field
(`repeated_run_stability.stabilization_seconds`), so a retained report
without it is read as a report written before this corrective rather than as
a malformed one; the runner's output, exit status, and refusal vocabulary
are unchanged. The closure-record edits are factual and keep `closed`. The
roadmap correction changes no milestone disposition and adds no milestone.

## 8. Security review

The runner reads the rendered fixture's posture vocabulary only and writes
the posture value into the report; the failure stub carries no credential,
prompt, body, upstream URL, or host path. The retained evidence stays
secret-free. The new guard reads committed files only. No production
surface, authentication path, or transport behavior changed.

## 9. Documentation and operations

- `docs/deployment.md` now describes the startup line as carrying the same
  two-space indent `check-config` prints, which is what
  `rust/src/runtime.rs:3720` emits.
- ADR-0040's Context paragraph describes a 2x2 factorial and calls the
  deciding figure the server's. Accepted ADRs are immutable, so the erratum
  is recorded in the M009 record's §9 and in the roadmap's M009 resolution,
  and the ADR's Decision is unchanged.
- `CHANGELOG.md` is untouched: no operator-visible behavior changed, and
  the record's own corrected claims are evidence, not operation.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The six local paced-stream controls remain `not-measured`. | The M009 local streaming row stays `partial`, and no local streaming comparison exists. | Re-run those controls on representative hardware as future evidence; this record does not claim them. |
| low | The retained `diag` reports record no duration, and the window is recorded only by runs made after this corrective. | A reader cannot read the window from the retained reports. | None required: a future run records it, and the record states the limitation. |

No critical or high finding is open, and no corrective plan is named.

## 11. Roadmap disposition

Closed as a corrective; the implementation is committed as `8116ab1b`. The
deployment-capacity roadmap records M010 in its milestone status table with
this record's disposition and carries the implementation resolution. M009
stays closed with its negative outcome, and `public-deployment` M008 stays
blocked and is not touched: nothing in this corrective unblocks it. M006
stays blocked.

## 12. Registry updates

`plans/registry.md` records M010 as implemented with this record, the
deployment-capacity subsystem row reads M001–M005 and M007–M010 closed with
M006 blocked, the registration paragraph states the corrective as
implemented and closed, and the two sentences that called the figure the server's now
name the fixture's counter. `plans/subsystems/deployment-capacity-roadmap.md`
records row 10 as closed and carries the implementation resolution. No
closed milestone is reopened and no accepted ADR is changed.
