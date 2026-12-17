# Deployment Capacity Milestone 7 — Closure Evidence and Roadmap Reconciliation

Status: implemented

Repository baseline: `e7cd7f05` (branch
`feat/routing-exposure-provider-family-correction`), schema head v86. This
milestone claims no migration and no production behavior change.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-7--closure-evidence-and-roadmap-reconciliation-corrective`

Source review:

- The 2026-12-12 review of `plans/subsystems/deployment-capacity-roadmap.md`
  at `e7cd7f05`, which found six bounded evidence and documentation defects
  and one durable-guard weakness across the four closed milestones.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (accepted): decision 7 is preserved — this milestone changes no gate,
  bridge, runtime, or selection lock.
- None required: no reload classification, authentication semantics,
  generation/lease/fencing ownership, protocol, or public compatibility
  surface changes.

Primary class: infrastructure

## 1. Objective

Make the deployment-capacity M001–M004 closure records state exactly what
their evidence shows, and make the roadmap state the design the four
milestones shipped. The corrective adds the missing denial-path and
active-reservation evidence, makes the retention index guard read the
shipped statement, corrects three transcription errors, and records the
M001–M004 implementation resolutions in the roadmap. It changes no
production behavior.

## 2. Why this milestone is ready

M001–M004 are closed, so the records being corrected are stable and the
findings are bounded to named rows and sentences. No milestone is reopened,
no dependency is outstanding, and the only production-adjacent edit is a
crate-private statement seam that does not change the SQL text. The review
already named every owner and every acceptance condition, so the corrective
can run as one pass.

## 3. Current implementation evidence

The corrective covers seven items from the review. None is a runtime defect;
each is a record, a test, or a roadmap sentence that does not match the shipped
code. The review's separate note about the registry row's length is out of
scope.

1. `plans/closure/deployment-capacity/003-status.md` §2 marks
   `No pending request, active reservation, or consumed registration row is ever selected`
   as `pass`, while the same record §1 and §4 say the plan wording was not
   verified as written and the reserved request is retired with its
   reservation. The cited test, `rust/tests/runtime_lifecycle_r008.rs:484`,
   asserts the post-tick state, not the plan sentence.
2. `plans/closure/deployment-capacity/002-status.md` §2 marks
   `Every denial and policy outcome is identical to baseline` as `pass` on one
   revoked-credential test (`rust/tests/fused_admission_read.rs:309`), while
   §4 says the per-denial enumeration was not performed.
3. `plans/closure/deployment-capacity/002-status.md` §1 says two acquisitions
   apply `instead of four`. The source plan says five serialized reads to two
   (`plans/implementation/deployment-capacity/002-fused-admission-read.md` §1),
   and the implementation commit counts four always-on reads plus the
   optional funding read. The qualifier is missing from the record and from
   the three registry summaries: the deployment-capacity subsystem row, the
   M002 plan row, and the M002 closed-milestone row.
4. `plans/closure/deployment-capacity/001-status.md` §4 and `002-status.md`
   §4 report `0 ignored`; `003-status.md` and `004-status.md` report the same
   two pre-existing ignored tests
   (`rust/tests/dashboard_ttft_qualification.rs:290`,
   `rust/tests/embeddings_api.rs:381`). Nothing between the runs adds them.
5. `plans/closure/deployment-capacity/004-status.md` §4 omits
   `uv run python scripts/validate_runtime_package_boundary.py` from its
   command list while reporting that validator as `status: pass`.
6. `plans/subsystems/deployment-capacity-roadmap.md` still states designs the
   closures replaced: §5 reuses `DeploymentProfileError::MissingPrerequisite`
   and a `declared` field, §6 requires the `routing-policy-capacity` M003
   overflow vocabulary, §7 M002 puts the access state in the fused admission
   read, and §4 still describes five hot-path reads.
7. `rust/tests/runtime_lifecycle_r008.rs:549` prepares a hand-written copy of
   the request-retirement statement. The shipped statement is built in
   `rust/src/db/connection.rs::cleanup_retention` (`:1455`) and ordered by
   `delete_old_ordered` (`:2192`); a future edit to the shipped predicate
   would not fail the copy.

### Why verification missed them

The closure matrices were written from the plan requirement text and the
implementation intent, not from a per-row reading of what each cited test
asserts. The M002 revoked-credential test was treated as representative of
the denial surface even though §4 recorded that the enumeration was not
performed. The M003 test asserted the post-tick state, but the row kept the
plan's broader wording. The index test was written in the integration target
where the production statement is unreachable, so it mirrored the SQL and the
row then described the mirror as the statement the tick runs. The ignored
counts were transcribed from a run summary rather than the run final line and
the `0 ignored` figure was repeated from M001 into M002. The roadmap was
treated as a historical workstream statement and only its status table was
updated, so its design sentences were never reconciled with the deviations
the closure records had already recorded.

## 4. Invariants that must not regress

- No production behavior changes: no default, timeout, pool size, admission
  decision, response status, retention window, or stored row moves.
- The closure records are corrected only as factual corrections. Their
  disposition stays `closed`, and no finding becomes critical or high.
- A corrected matrix cell is `pass` only when the cited evidence supports the
  whole restated statement. Otherwise it is `partial` and names the covered
  and uncovered paths.
- The roadmap resolutions describe the shipped code; they do not authorize a
  new design or reopen a closed milestone.
- The retention index guard reads the shipped statement, not a copy.
- No second refusal vocabulary, no second limiter, and no concurrency
  authority changes. ADR-0013 decision 7 is preserved.

## 5. Scope

### In scope

- The four closure-record corrections listed in §3.
- One per-denial outcome-equivalence test for the M002 refusal paths.
- One pending-request-with-active-reservation test for M003.
- One shipped-statement retention index guard.
- One `Implementation resolutions (M001–M004)` block in the roadmap.
- One tooling guard for that block, and the registry/roadmap status rows.

### Explicitly out of scope

- Any request-path, storage, configuration, or operator-surface behavior
  change.
- Reopening M001–M004 scope or changing a closure disposition.
- `public-deployment` M008 measurement, the M005 storage decision, and the
  M006 qualification.
- Trimming the registry subsystem row for style. The review recorded the
  duplication as a note, not a finding.

## 6. Required production changes

No request-path, storage, configuration, or operator behavior change. The one
production-adjacent edit is a crate-private statement seam in
`rust/src/db/connection.rs`: the request-retirement predicate and ordering
become named constants used by both `cleanup_retention` and a unit test. The
SQL text does not change.

The corrective edits, by owner:

- `plans/closure/deployment-capacity/001-status.md` and `002-status.md`: the
  ignored count becomes two, and M002 §1 gains the four-always-on-plus-optional
  qualifier.
- `plans/closure/deployment-capacity/002-status.md`: the denial row becomes
  `partial` naming the covered and uncovered paths until work package B
  lands, then `pass` only for the enumerated set.
- `plans/closure/deployment-capacity/003-status.md`: the never-delete row
  states the verified guarantee and becomes `pass` only after work package C
  proves a pending request and its active reservation survive.
- `plans/closure/deployment-capacity/004-status.md`: the command list gains
  the runtime-package-boundary validator.
- `plans/registry.md`: three M002 summaries gain the qualifier. The M007 plan
  and subsystem rows are registered with this plan.
- `plans/subsystems/deployment-capacity-roadmap.md`: the audit-baseline note
  and the Milestone 7 status row are already in place; §5, §6, and §7 M002 are
  corrected by the resolutions block.
- `rust/tests/fused_admission_read.rs`: the denial matrix.
- `rust/tests/runtime_lifecycle_r008.rs`: the active-reservation case; the
  hand-written query-plan block is removed.
- `rust/src/db/connection.rs`: the statement constants and the unit test.
- `tests/tooling/test_deployment_capacity_resolutions.py`: the new guard.

## 7. Ordered work packages

### Work package A — Record truthfulness corrections

Intent: the records stop claiming more than their evidence shows.

Required changes: the M001/M002 ignored counts; the M002 §1 acquisition
qualifier; the M002 denial row and the M003 never-delete row become `partial`
with the uncovered part named; the M004 command list gains the boundary
validator. The three registry summaries and the closure record use the same
five-read wording.

Acceptance evidence: every corrected sentence matches §3; no disposition
changes; `git diff` shows no production file.

### Work package B — M002 denial-path matrix

Intent: the denial row is supported by the test the plan asked for, not by one
representative refusal.

Required changes: in `rust/tests/fused_admission_read.rs`, drive each named
denial path through the router and assert the status and body the owning
handler already returns: revoked credential, scope refusal, epoch mismatch,
budget refusal, and missing policy. Reuse the existing fixture; do not widen a
production surface to make a path reachable.

Acceptance evidence: each path has a named assertion; the M002 row is `pass`
only for the enumerated set and names any path that could not be constructed.

### Work package C — M003 active-reservation evidence

Intent: the never-delete row states the guarantee the code provides and proves
it.

Required changes: in `rust/tests/runtime_lifecycle_r008.rs`, seed a pending
request with a reservation and assert both survive a tick. Keep the terminal
request case as the retired-together case. Restate the row as the verified
guarantee: a pending request and its active reservation survive; a terminal
request and its settled reservation may be retired together.

Acceptance evidence: the new case passes; the row is `pass` against the
restated guarantee and no longer quotes the plan sentence the code does not
provide.

### Work package D — Shipped-statement index guard

Intent: the index assertion fails if the shipped statement stops using
`idx_requests_started`.

Required changes: in `rust/src/db/connection.rs`, name the request-retirement
predicate and ordering as constants used by `cleanup_retention` and by a
`#[cfg(test)]` unit test. The unit test prepares
`EXPLAIN QUERY PLAN DELETE` from those constants and asserts
`idx_requests_started`. Remove the hand-written SQL copy from
`rust/tests/runtime_lifecycle_r008.rs`; keep its behavioral assertions.

Acceptance evidence: the unit test fails if the ordering or predicate loses the
index; the integration test no longer carries a second statement.

### Work package E — Roadmap resolutions and guard

Intent: the roadmap states what shipped, and the resolutions cannot silently
disappear.

Required changes: the §4 audit-baseline note and the Milestone 7 status row are
in place. Add `### Implementation resolutions (M001–M004)` to
`plans/subsystems/deployment-capacity-roadmap.md` after §5, naming the M001
refusal vocabulary and `declaration` field, the M002 access-state split, the
M003 batch-limit and ordering resolution with the verified never-delete
guarantee, and the M004 interface discharge and rate-ceiling move. Correct §5,
§6, and §7 M002 in place or mark the superseded sentence and point at the
block. Add `tests/tooling/test_deployment_capacity_resolutions.py`: the block
exists, names the four resolutions, and the text before the heading no longer
contains the superseded sentences.

Acceptance evidence: the guard passes on the corrected roadmap and fails when
the block or a resolution is removed; the roadmap no longer states a design
the code contradicts.

### Work package F — Closure record and status reconciliation

Intent: the corrective is closed through its own record.

Required changes: write `plans/closure/deployment-capacity/007-status.md` with
sections 1–12; update the roadmap row 7 and the registry row to `implemented`;
name every corrected finding and its evidence.

Acceptance evidence: the closure record cites the new tests and the corrected
lines; the registry and roadmap move in the same commit; no open critical or
high finding remains.

## 8. Failure, cancellation, restart, contention semantics

The corrective adds no runtime path, no task, no state, and no failure mode.
The `db/connection.rs` seam must not change the SQL text, the per-batch
transaction boundary, or the stop conditions; its unit test asserts the
statement plan, not its execution. A denial path that cannot be constructed
from the existing fixtures is reported and its cell stays `partial`;
production code is not widened to make a test reachable. The tests run
serially (`--test-threads=1`).

## 9. Compatibility and migration

No migration, no schema change, no configuration leaf, no protocol change, and
no stored state. The closure-record edits are factual corrections and keep the
`closed` disposition. The roadmap resolutions are documentation and do not
change a milestone disposition. The `db` constants are crate-private and are
not a public compatibility surface. The registry and roadmap status rows are
the only control-surface changes.

## 10. Required tests

- `rust/src/db/connection.rs` unit tests: the shipped request-retirement
  statement plan names `idx_requests_started`; a zero target still retires
  nothing.
- `rust/tests/runtime_lifecycle_r008.rs`: a pending request with an active
  reservation survives a tick; the existing target, exhaustion, and terminal
  reservation cases keep their assertions.
- `rust/tests/fused_admission_read.rs`: every named denial path keeps the
  status and body its handler already returns.
- `tests/tooling/test_deployment_capacity_resolutions.py`: the roadmap block
  and the absence of the superseded sentences before it.

Serial execution (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test fused_admission_read -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r008 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib db:: -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

## 12. Documentation updates

- The four closure records named in §6.
- `plans/subsystems/deployment-capacity-roadmap.md`: the implementation
  resolutions. The audit-baseline note and the Milestone 7 status row are
  registered with this plan.
- `plans/registry.md`: the M002 qualifiers. The M007 rows are registered with
  this plan.
- `CHANGELOG.md` is not touched: this milestone changes no operator-visible
  behavior.

## 13. Acceptance criteria

- The M002 denial row is supported by a test for each named path, or is
  `partial` with the uncovered path named.
- The M003 never-delete row states the verified guarantee and is supported by a
  pending-request-with-active-reservation test.
- The M002 acquisition sentence, the record, and the three registry summaries
  name the optional funding read.
- The M001/M002 ignored counts agree with the recorded run and with M003/M004.
- The M004 command list includes the runtime-package-boundary validator it
  reports.
- The retention index guard reads the shipped statement and fails when the
  shipped ordering loses the index.
- The roadmap has one `Implementation resolutions (M001–M004)` block, no
  superseded sentence remains unmarked, and the tooling guard passes.
- No production behavior changed; the full serial matrix passes.

## 14. Stop conditions

Stop and report rather than improvise when: a denial path cannot be constructed
from the existing fixtures without changing production behavior; an active
reservation is not representable in the current schema (restate the guarantee
and mark the cell `partial` instead of inventing a state); the `db` seam would
change the SQL text or the tick behavior; a correction would reopen a closed
milestone's behavior; or the roadmap resolution would authorize a design the
four milestones did not implement.

## 15. Closure evidence required

The closure record must contain: the six corrections with their before and
after wording; the per-denial matrix with each path and its status and body;
the active-reservation case; the shipped-statement query plan; the roadmap
resolutions block and its guard; the commands run with results; and the
statement that no production behavior changed.

## 16. Handoff notes

- Rust tests are serial; do not parallelize the suite.
- Keep the closure dispositions `closed`. The corrections are factual.
- Do not rewrite the original closure records beyond the named cells and
  counts. The corrective record carries the new evidence.
- The `artifacts/eggpool-eggfetch-030` submodule is expected to show as
  modified; never stage it.
- The registry and roadmap move in the same commit as the plan status change.
- Do not trim the registry subsystem row for style; that note is out of scope.
