# Deployment Capacity Milestone 10 — M009 evidence claims and record corrections

Status: implemented

Repository baseline: `8ae55bd5` (branch
`feat/routing-exposure-provider-family-correction`), schema head v86. This
milestone claims no migration and no production behavior change.

Corrective pass over:

- `plans/implementation/deployment-capacity/009-evidence-gated-public-serving-concurrency.md`
- `plans/closure/deployment-capacity/009-status.md`
- `plans/implementation/deployment-capacity/008-declared-envelope-concurrency-diagnostics.md`
- `plans/closure/deployment-capacity/008-status.md`

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-9--evidence-gated-public-serving-concurrency`
- `plans/subsystems/deployment-capacity-roadmap.md#milestone-8--declared-envelope-concurrency-diagnostics`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture` (the evidence
  gate: a structural concurrency claim changes only against comparable
  measurements taken under the deployment that motivates it)

Applicable ADRs:

- `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md`
  (accepted) — the evidence gate stands; this pass changes no decision.
- `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`
  (accepted) — its Decision stands unchanged: nothing shipped and nothing was
  reverted again. Its Context paragraph describes a design the comparison did
  not run. Accepted ADRs are immutable, so the erratum is recorded in the M009
  closure record and in this roadmap, never by editing the ADR.

Primary class: infrastructure

## 1. Objective

Make the retained M009 evidence index, the M009 closure record, the M008
closure record, and the M008 operator documentation state exactly what the
retained reports and the shipped runner contain, and make the runner record
the facts those claims need — the stabilization window it used and the declared
posture on every report it writes — so the next run can support a claim the
current evidence cannot. Nothing in the request path, the runtime, the
transport ceiling, the storage path, or the configuration surface changes.

## 2. Why this milestone is ready

M009 is closed with a negative outcome and M008 is closed; no hard dependency
is outstanding. `public-deployment M008`, the only hardware dependency either
milestone names, stays exactly as blocked as it was and is not touched here.
ADR-0039 and ADR-0040 are accepted, so the gate and the no-go decision are
settled. The corrective runs against retained reports that are present in the
worktree and a runner that is in-tree, so every work package is executable
without representative hardware; the one fact that needs hardware — a re-run of
the local paced-stream controls — is registered as future evidence rather than
claimed.

The 2026-12-13 review of the three closures at `8ae55bd5` found eight bounded
defects. This milestone is their corrective pass. It adds no capability, no
policy, no measurement, and no wire surface.

### Why earlier verification missed these

- The matrices were written from the source plans' requirement wording, not
  from what each cited test asserts or what each retained report carries. A
  requirement sentence that names a quantity the harness never produced read as
  satisfied because the cited cell existed and passed.
- The runner's deciding field is named `observed_peak_open_streams`, and the
  record describes the name rather than its producer: at
  `scripts/qualification_sbc.py:3080` the value is the fixture's own paced
  counter from `:924`, not a server-side connection count. No test compares
  the report's field with the quantity the record says it is.
- The `-stab30-` cell names were read as the configured window. No report
  records a duration, and `STABILIZATION_SECONDS` has no command-line flag,
  so nothing could compare the label with the value the runner used.
- The posture row was checked against the grid's passing cells only. A failed
  cell is a stub written by a different reporting path, and that path never
  wrote `environment`.
- `tests/tooling/test_closure_record_citations.py` never listed the
  deployment-capacity M008 or M009 records or the request-admission-wire M013
  record, so none of the three was held to any citation, template, or
  closure-claim rule. The guard also checks only that a cited range exists;
  it never checks what the cited line contains, so a line that moved by a
  whole block still resolved.
- The roadmap and the evidence index were treated as narrative, and
  ADR-0040's Context as untouchable, so the factorial claim was never
  reconciled with the cells that were run.

## 3. Current implementation evidence

At `8ae55bd5`:

1. **The deciding metric is the fixture's counter.** `scripts/qualification_sbc.py:924`
   records `peak_active_streams` from the paced-stream fixture, and `:3080`
   writes it into `observed_peak_open_streams`. The grid cells measure client
   request concurrency: `grid/ctl-rt0-c1024-c256-r1.json` carries
   `benchmark.runs.concurrent_native_responses_streaming.request_count = 1000`
   and `grid/ctl-rt0-c1024-c1024-r2.json` carries `1024`. Yet
   `plans/closure/deployment-capacity/009-status.md:55`, `:94`,
   `artifacts/qualification/deployment-capacity-m009/README.md:88`, and
   `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md:65`
   call the figure the server's observed open streams.
2. **The streams row measures something else.** `plans/closure/deployment-capacity/009-status.md:94`
   requires "Measure 64, 256, and 1,024 simultaneously open streams plus a
   bounded cell above the current ceiling" and records `pass`. What was run is
   64, 256, 1,024, and 1,025 concurrent client requests, with the fixture's
   own stream counter recorded as the observed peak.
3. **The local streaming controls are unmeasured.** `plans/closure/deployment-capacity/009-status.md:95`
   records `pass`. All six `grid/local-*` cells report
   `concurrent_native_responses_streaming` as `not-measured`, because the
   paced-stream profile is opt-in: `scripts/qualification_sbc.py:2949-2952`
   returns the `not-measured` outcome that names
   `--provider-latency-profile paced-stream`. Only the finite control ran at
   concurrency 16.
4. **The stabilization window is 3 seconds, not 30.** `scripts/qualification_sbc.py:126`
   defines `STABILIZATION_SECONDS = 3.0`; it is used at `:4586`, `:4699`,
   `:4816`, `:4920`, and the `:5113` drain, and the command line exposes
   no stabilization option (`:5486-5491` offers only
   `--provider-latency-profile`). No report records the value: the one
   completed `diag` report (`diag/cand-rt4-c4096-c1025-stab30-r1.json`) has
   `repeated_run_stability` with twelve samples and no duration, and the nine
   failed `diag` stubs carry only
   `{manifest, plan, reason, schema_version, status}`. The
   `plans/closure/deployment-capacity/009-status.md:336` finding and
   `artifacts/qualification/deployment-capacity-m009/README.md:125-126` both
   say the failure survives a 30-second window, and the ten `diag` cell names
   say `-stab30-`.
5. **The posture claim is universal and false.** `plans/closure/deployment-capacity/009-status.md:91`
   records `pass` with "Every retained report records the declared posture as
   `public`". Of 108 retained JSON reports, 39 carry no `environment`: 11
   failed grid cells, 9 `diag` reports, 4 `attribution` reports, 3
   `preauth` probes, 10 `discarded` reports, and 2 failed baseline cells
   (`baseline/baseline-public-paced-c1024-r1.json` and `-r2`). The runner
   writes `environment.declared_capacity_posture` at `:3927-3928` on the
   completed report path only.
6. **The comparability claim describes a design that was not run.**
   `artifacts/qualification/deployment-capacity-m009/README.md:18` and
   `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md:50`
   describe a 2x2 factorial with three repetitions per cell. The grid ran two
   arms at 64, 256, and 1024 (`ctl-rt0-c1024` and `cand-rt4-c1024`, three
   repetitions each), the two 4096 arms only at 1025 (`cand-rt0-c4096` and
   `cand-rt4-c4096`, three repetitions each), no 1025 cell for
   `cand-rt4-c1024`, and six local cells at concurrency 16. The
   `attribution` comparison ran five cells — three repetitions at 1024, one
   at 1025, one at 256 — of which only the 256 cell passed, and that cell
   issued 256 requests (`attribution/head-203ec895-c256-r1.monitor.txt`:
   `WORKERS=256 REQUESTS=256`) against the grid's 1000. The
   counts are already recorded per cell (`scripts/qualification_sbc.py:3074-3075`),
   so nothing is missing from the reports: the record states each cell's
   counts and treats a cross-family difference as descriptive rather than
   as comparability. Equalising the counts is a re-run, not a correction.
7. **The M008 document contradicts the shipped startup output.**
   `docs/deployment.md:175` says the same text appears at startup "without
   `check-config`'s two-space indent". `rust/src/runtime.rs:3720` prints
   `println!("  {line}")`, the same two-space indent `check-config` prints
   at `:3219-3221`.
8. **The M008 record cites lines that do not contain what it names.**
   `plans/closure/deployment-capacity/008-status.md:50` cites
   `rust/src/deployment.rs:1066` and `:51` cites `:1088`. The scenario
   arithmetic test is at `:1082` and the no-projection test at `:1104`; the
   cited lines are inside the preceding test region and name neither.

The M009 record's own §10 high row also states its required action as "None.",
which is a rejected candidate result, not a resolved action. The convergence
failure at concurrency 1024 and 1025 remains a named medium finding owned by
the request-lifecycle owners, and this plan registers no milestone under
another subsystem for it.

## 4. Invariants that must not regress

- No production behavior changes: no default, pool size, timeout, admission
  decision, response status, retention window, ceiling, or stored row moves.
  The reverted implementation stays absent: `rust/src/deployment.rs` holds no
  serving-capacity projection, `rust/src/main.rs` builds the
  `current_thread` runtime, and `rust/src/server/mod.rs` keeps 1,024
  connections and 1,024 in-flight requests.
- The M009 no-go stands. ADR-0040's Decision, ADR-0039's gate, and the
  milestone's closure disposition `closed` are unchanged; this pass corrects
  facts, not decisions.
- A corrected matrix row is `pass` only when the cited evidence supports the
  whole restated statement; otherwise it is `partial` and names the reports
  the statement does not cover.
- Accepted ADRs are never rewritten. The ADR-0040 Context erratum is carried
  by the closure record and this roadmap.
- The retained evidence tree is committed, and its reports are immutable:
  no `.json`, `.monitor.txt`, or `.threads.txt` file is edited, and the
  tracked index `README.md` is the one evidence edit. A closure record
  still may not cite a line inside `artifacts/` — the citation guard
  rejects that categorically
  (`tests/tooling/test_closure_record_citations.py:106-107`), which is why
  record 009 stays outside `CLOSURE_RECORDS`. A tooling guard may read a
  committed evidence file
  (`tests/tooling/test_persistence_m004_evidence.py` does), so the claim
  guard reads the tracked index and asserts its corrected claims.
- The runner stays non-shipping, loopback-only, aggregate-only, and outside
  CI. Its refusal, stop, and exit semantics are unchanged; the new flag has
  the same default the constant had.
- The fixture keeps its declared `[deployment].capacity = "public"`, its two
  enabled accounts, its 32-connection provider fan-in, and its paced-stream
  profile.
- One commit carries one status change in `plans/registry.md`.

## 5. Scope

### In scope

- The eight corrections in §3, in the M009 closure record, the M009 evidence
  index, the M008 closure record, and `docs/deployment.md`.
- The runner additions that make the window and the posture recordable.
- The citation guard extension and one record-claim guard.
- The roadmap's M009 implementation resolution, its row 10, and the registry
  rows.

### Explicitly out of scope

- Any runtime flavor, transport ceiling, body budget, admission, queueing,
  storage, or configuration change.
- Re-running the paired comparison, the `diag` cells, or the local paced
  stream controls. That needs representative hardware and is future evidence,
  not an exit condition here.
- Closing `public-deployment M008`, or changing its blocked state.
- The convergence-failure attribution milestone. It belongs to the
  request-lifecycle owners and is a recorded medium finding, not this scope.
- The request-admission-wire M013 record and its citations;
  `plans/implementation/request-admission-wire/014-m013-closure-citation-correction.md`
  owns those.
- Rewriting any closure record beyond the cells and sentences named here, and
  trimming registry prose for style.

## 6. Required production changes

None. Every edit below is a record, a document, a guard, or non-shipping
tooling.

**Runner (`scripts/qualification_sbc.py`).** Add `--stabilization-seconds`
(type float, default 3.0) beside `--provider-latency-profile`
(`:5486-5491`), thread the value through the four waits (`:4586`, `:4699`,
`:4816`, `:4920`) and the `:5113` drain, stamp it as
`repeated_run_stability["stabilization_seconds"]` on every completed report,
and stamp it on the failure report as well. Write
`environment.declared_capacity_posture` on the failure report too, so a failed
cell keeps the posture it ran under. Document in the runner's own docstring
that `observed_peak_open_streams` is the fixture's paced-stream counter, not
a server-side connection count. Do not rename the retained field: a rename
would break comparability across the retained and future reports, and the
record correction states whose counter it is instead.

**Records and documents.** Correct the sentences in §3 items 1, 2, 3, 4, 5, 6,
7, and 8 at their named lines, keeping each record's `closed` disposition.
Restate the M009 §10 high row's required action as leading `Resolved`, so the
record states what ADR-0040 actually settles. In the M009 record's §11, state
that the correctable claims were corrected and that the six local paced-stream
controls stay `not-measured` until they run on representative hardware; do
not link the still-open M010 plan from the record.

**Guards.** Extend `tests/tooling/test_closure_record_citations.py` with the
M008 closure record in `CLOSURE_RECORDS`, and add an `ANCHORS` table that
pins, for a cited `path:line`, the symbol the line must contain, with the two
corrected M008 test citations. Add
`tests/tooling/test_deployment_capacity_claims.py` to pin the corrected M009
sentences and the corrected `docs/deployment.md` sentence against the code
and the runner. Extend `tests/tooling/test_qualification_sbc.py` for the new
flag and the stamped fields.

## 7. Ordered work packages

### Work package A — The runner records the window and the posture (infrastructure)

Intent: the next run can support the claims the record currently makes.

Required changes: the `--stabilization-seconds` flag with its unchanged 3.0
default, the stamped window on completed and failed reports, the posture on
failed reports, and the counter's source stated in the docstring. The
`request_count` and `client_concurrency` each cell already records
(`:3074-3075`) are not duplicated into `repeated_run_stability`.

Acceptance evidence: `--stabilization-seconds` defaults to 3.0 and a supplied
value reaches the stamped field; a synthetic failed cell carries both
`environment.declared_capacity_posture` and the window; the runner's usage
output lists the flag; the retained reports are unchanged on disk.

### Work package B — The M009 record states what its reports contain (records)

Intent: a reviewer reading the record learns the measured quantity, the
measured controls, and the window the runner used.

Required changes: the §1 sentence at `:55` names the fixture's counter; the
§2 rows at `:91`, `:94`, and `:95` are restated and re-graded (`:91`
`partial` naming the 39 reports; `:94` restated as concurrent client
requests plus the fixture's observed stream peak; `:95` `partial` naming the
six `not-measured` local streaming controls); the §10 finding at `:336`
states the 3.0-second window the runner used and that the retained `diag`
reports do not record a duration; the §10 high row's action leads
`Resolved`; §11 states the evidence limitation without linking this plan.

Acceptance evidence: the claim guard in work package E fails if any of the
corrected sentences returns, and passes on the corrected record; the record's
`closed` disposition, one `Status:` line, and sections 1–12 are unchanged.

### Work package C — The evidence index and the ADR erratum (documents)

Intent: the index describes the comparison that ran, and the ADR's overstated
Context is answered without touching the record.

Required changes: correct `README.md:18` to the executed design (two arms at
64, 256, and 1024; two 4096 arms only at 1025; no 1025 cell for the
four-thread/1024 arm; six local cells; the `attribution` cells with their
repetitions and request counts), `:56` and `:65` to the 3.0-second window
and the `stab30` label's origin, `:87-88` to the fixture's counter, and
`:125-126` to the 3.0-second window; state in the M009 record's §9 that
ADR-0040's Context description is superseded as a factual matter by the
record's corrected description, with the ADR's Decision unchanged.

Each `attribution` row in the index names its `WORKERS`/`REQUESTS` pair and
is not compared against a grid cell with a different count.

Acceptance evidence: no sentence in the index or the record calls the counter
the server's, claims a 2x2 factorial over the whole grid, or claims a
30-second window or compares an `attribution` cell with a grid cell of a
different request count; the retained reports are not edited, and the claim
guard fails if any of them returns.

### Work package D — The M008 startup sentence (documents and a test)

Intent: the shipped operator document describes the shipped output.

Required changes: correct `docs/deployment.md:175` so the startup line is
described as carrying the same two-space indent `check-config` prints;
extend `rust/tests/capacity_posture.rs` so the startup line's leading two
spaces are asserted where the line is exercised, and pin the document sentence
in the claims guard against `rust/src/runtime.rs:3720`.

Acceptance evidence: the focused target passes; the claims guard fails when
the document again claims an unindented startup line or the formatter drops the
indent.

### Work package E — The stale citations and the citation guard (records and tooling)

Intent: a cited line names what the record says it names, and the record is
held to the guard.

Required changes: correct `plans/closure/deployment-capacity/008-status.md:50`
to `rust/src/deployment.rs:1082` and `:51` to `:1104`, naming the two test
functions; add the M008 record to `CLOSURE_RECORDS`; add the `ANCHORS` tuple
and its test, with one entry per corrected citation; write
`tests/tooling/test_deployment_capacity_claims.py` so it reads record 009,
`docs/deployment.md`, the tracked index, `rust/src/runtime.rs`, and the
runner, asserting the absence of each overstated sentence and the presence
of the counts, the executed design, and the 3.0-second window.

Acceptance evidence: the guard passes on the corrected record; a self-test
fails when a citation keeps a valid but wrong line; the claims guard fails
when an overstated sentence is restored and passes on the corrected record
and index; the record's template, vocabulary, citation, and closure-claim
rules all pass now that it is covered.

### Work package F — Roadmap, registry, and closure (planning)

Intent: the control surface states the corrective and the corrected fact.

Required changes: correct the M009 implementation resolution in
`plans/subsystems/deployment-capacity-roadmap.md` so the peak-stream fact is
the fixture's and the window is 3.0 seconds; add row 10 to §12 and the
Milestone 10 body; correct both registry sentences that call the figure
the server's — the subsystem row at `plans/registry.md:155` and the
status row at `:681`, each carrying `the server's observed peak open
streams stayed at or below 34` — and update the M010 rows and the
correction paragraph.

Acceptance evidence: the roadmap and registry agree with the plan and the
record; `test_milestone_identifiers` and `test_plan_status_consistency`
pass; the corrective is closed through `plans/closure/deployment-capacity/010-status.md`.

## 8. Failure, cancellation, restart, contention semantics

The corrective adds no request path, task, state, or failure mode. The runner
change must not alter the runner's refusal, stop, or exit semantics: a refused
cell still fails, a non-converged cell still reports the reason, and the new
flag changes no decision. A cell that cannot be re-run stays `not-measured`
and is named; production tooling is not widened to make a measurement
reachable. The guards are pure file assertions, so they add no concurrency
behavior. Rust tests run serially (`--test-threads=1`).

## 9. Compatibility and migration

No migration, no schema change, no configuration leaf, no protocol change, and
no stored state. The report schema gains one optional field
(`repeated_run_stability.stabilization_seconds`), so a retained report
without it is read as a report written before this corrective rather than as
a malformed one; the runner's output, exit status, and refusal
vocabulary are unchanged. The closure-record edits are factual corrections and
keep `closed`. The roadmap correction is documentation and changes no
milestone disposition. The registry and roadmap rows are the only control
surface changes. ADR-0040 is unchanged; changing its Decision would be a new
ADR and is out of scope.

## 10. Required tests

- `tests/tooling/test_qualification_sbc.py`: the flag's default and
  round-trip, the stamped window, and the posture on a failed cell.
- `tests/tooling/test_closure_record_citations.py`: the M008 record covered,
  the anchor entries, and a self-test for a valid but wrong line.
- `tests/tooling/test_deployment_capacity_claims.py` (new): the absence of
  each overstated sentence in record 009 and in the tracked index, the
  presence of the counts, the executed design, and the 3.0-second window,
  and the `docs/deployment.md` sentence against `rust/src/runtime.rs`; it
  reads committed files only and edits no retained report.
- `rust/tests/capacity_posture.rs`: the startup line's two-space indent, plus
  the existing declared, local, and inherited cases.
- `tests/tooling/test_deployment_capacity_resolutions.py`,
  `tests/tooling/test_milestone_identifiers.py`, and
  `tests/tooling/test_plan_status_consistency.py`: unchanged behaviour after
  the roadmap and registry edits.

## 11. Required verification commands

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
uv run pytest tests/tooling/test_qualification_sbc.py -q --tb=short
uv run pytest tests/tooling/test_closure_record_citations.py -q --tb=short
uv run pytest tests/tooling/test_deployment_capacity_claims.py -q --tb=short
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

## 12. Documentation updates

- `plans/closure/deployment-capacity/009-status.md` — the corrected rows and
  the erratum note.
- `plans/closure/deployment-capacity/008-status.md` — the two citations.
- `artifacts/qualification/deployment-capacity-m009/README.md` — the executed
  design, the window, and whose counter decides.
- `docs/deployment.md` — the startup-indent sentence.
- `plans/subsystems/deployment-capacity-roadmap.md` — the M009 resolution and
  row 10.
- `plans/registry.md` — the subsystem row at `:155`, the status row at
  `:681`, the M010 rows, and the correction paragraph.
- `CHANGELOG.md` is not touched: no operator-visible behavior changed.

## 13. Acceptance criteria

- Every corrected sentence is supported by the retained report or the shipped
  code it cites; no row claims more than its evidence.
- The record names the fixture's counter, the six `not-measured` local
  streaming controls, the 3.0-second window, and the 39 reports without a
  posture field, and keeps `closed`.
- The evidence index and the M009 record state the executed design, not a 2x2
  factorial with three repetitions per cell.
- The M008 record's citations resolve to the lines that contain the named
  tests, and the record is held to the citation guard.
- The startup sentence matches `rust/src/runtime.rs`.
- The record states each `attribution` cell's recorded `request_count` and
  compares none of them with a grid cell of a different count.
- The claim guard reads only committed files, the retained reports are
  unedited, and the M009 record does not link this plan.
- The runner offers the window flag, stamps it, and stamps the posture on a
  failed report.
- No production behavior changed and the full serial matrix passes.

## 14. Stop conditions

Stop and report rather than improvise when: a correction would need the
comparison re-run on representative hardware, or would need a cell that cannot
run here; a row cannot be supported even as `partial`; the record's
disposition would have to change; ADR-0040's Decision (not its Context) would
have to change, which needs a new ADR and a separate accepted decision; the
runner change would alter a refusal, stop, or exit semantic; the guard cannot
be written as a hermetic file assertion; the work would expand into the
request-admission-wire M013 record or the convergence-failure attribution; or
the evidence tree would have to be edited or staged.

## 15. Closure evidence required

The closure record must contain: before-and-after wording for all eight
corrections; the runner's flag, stamped window, and failed-cell posture with
the test results; the guard failing on an injected wrong line and passing on
the corrected record; the corrected `docs/deployment.md` sentence against the
runtime print; the roadmap and registry diffs; and the statement that no
production behavior changed, with the commands run and their results labelled
local versus CI truthfully.

## 16. Handoff notes

- Rust tests are serial; do not parallelize the suite.
- Keep every record's `closed` disposition and correct only the named cells
  and sentences. The M010 plan carries the new evidence; the record does not
  link it.
- Never edit a retained report; the only evidence edit is the tracked index
  `README.md`, and it is a document, not a workspace.
- Do not rename `observed_peak_open_streams`; document whose counter it is.
- Do not edit ADR-0040. The erratum belongs to the closure record and the
  roadmap.
- The `artifacts/eggpool-eggfetch-030` submodule is expected to show as
  modified; never stage it.
- The registry and roadmap move in the same commit as the plan status change.
