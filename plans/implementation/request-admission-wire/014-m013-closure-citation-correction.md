# Request Admission and Wire Milestone 014 — M013 closure citation correction

Status: ready

Repository baseline: `8ae55bd5` (branch
`feat/routing-exposure-provider-family-correction`), schema head v86. This
milestone claims no migration and no production behavior change.

Corrective pass over:

- `plans/implementation/request-admission-wire/013-principal-scoped-body-admission.md`
- `plans/closure/request-admission-wire/013-status.md`

Source roadmap:

- `plans/subsystems/request-admission-wire-roadmap.md#milestone-013--principal-scoped-raw-body-admission`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` —
  the retained-byte budget, its one gate, and its exact release are unchanged.
- `plans/000-long-term-specification.md#4-protocol-and-compatibility` — no
  public request shape, status, or terminal-evidence behaviour changes.

Applicable ADRs:

- None required. This is a factual citation correction in a closure record. It
  makes no ownership, protocol, configuration, persistence, or release
  decision.

Primary class: infrastructure

## 1. Objective

Make the three source citations in the M013 closure record resolve to the code
they name, and hold that record to the closure-citation guard the other
corrective records already pass. Nothing about the principal-scoped retained-
byte budget, its refusal scopes, its gate, or its release changes.

## 2. Why this milestone is ready

M013 is implemented and closed; the deployment-capacity records the plan also
touches are handled by `plans/implementation/deployment-capacity/010-m009-evidence-claims-and-record-corrections.md`,
which corrects its own records. There is no hard dependency: this plan's edits
are the three citations, the identifiers named beside them, and one entry in
the guard's covered list. The guard file is edited by both plans in disjoint
places — this plan adds a tuple entry and the citation lines, the other adds
the anchor mechanism and its own entries — so either order lands, and the
anchor entries here are append-only.

The 2026-12-13 review of the deployment-capacity M008 and deployment-capacity
M009 closures and the request-admission-wire M013 closure found this record's
citations stale.
The other findings are the deployment-capacity plan's; this plan takes only the
three citations that belong to this record.

### Why earlier verification missed it

- The record cites `rust/src/deployment.rs:307` and `:318` for the two
  public ceilings and `rust/src/request/resource_budget.rs:289` for the
  release path. The ceilings are at `:356` and `:367`, and
  `impl Drop for RawBodyReservation` is at `:303`: the citations sit 49 and
  14 lines before the code they name, and nothing re-resolved them after the
  surrounding code grew.
- `tests/tooling/test_closure_record_citations.py` never listed
  `plans/closure/request-admission-wire/013-status.md`, so the record was
  held to no citation, template, vocabulary, or closure-claim rule.
- Even when covered, the guard checks only that a cited file exists and the
  cited range falls inside its line count. Every one of these three ranges is
  valid; a line that moved by a whole block still resolves, which is why a
  wrong citation read as a passing one.

## 3. Current implementation evidence

At `8ae55bd5`:

- `plans/closure/request-admission-wire/013-status.md:51` cites
  `rust/src/deployment.rs:307` and `rust/src/deployment.rs:318` for the
  code-owned aggregate and per-user ceilings. The constants are
  `PUBLIC_RAW_BODY_AGGREGATE_BUDGET_BYTES` at `rust/src/deployment.rs:356`
  and `PUBLIC_RAW_BODY_PER_USER_BUDGET_BYTES` at `:367`; the cited lines
  are inside the preceding scenario-diagnostic region and name neither.
- `plans/closure/request-admission-wire/013-status.md:57` cites
  `rust/src/request/resource_budget.rs:289` for the exact release on the
  guard's final drop. `impl Drop for RawBodyReservation` is at `:303`; the
  cited line is inside `effective_ceiling` and names no release path.
- The record is absent from `CLOSURE_RECORDS` in
  `tests/tooling/test_closure_record_citations.py`, so its template shape,
  its section 2 result vocabulary, its section 10 severity vocabulary, and its
  closure claims are unguarded. Its three citations also resolve, which is why
  the existence check would have passed anyway.
- The record's own claims are otherwise sound: the M013 plan is `implemented`,
  the record is `closed`, no high or critical finding is open, it names no
  corrective plan, and its section 10 findings are medium and low.

## 4. Invariants that must not regress

- No production behavior changes: the principal-scoped retained-byte budget,
  the 512 MiB aggregate ceiling, the 64 MiB per-user share, the three refusal
  scopes, the fixed check order, the active-key bound, and the exact release
  are untouched.
- The record keeps its `closed` disposition, exactly one `Status:` line, and
  sections 1 through 12 in order.
- The corrected citations name the code the record describes: the aggregate
  ceiling, the per-user share, and the release path.
- The request-admission-wire M013 closure remains a historical record; this
  pass corrects three citations and adds no finding.
- No migration, configuration leaf, stored state, protocol value, or public
  request shape changes.
- The guard stays a hermetic file assertion and reads no retained evidence.
- One commit carries one status change in `plans/registry.md`.

## 5. Scope

### In scope

- The three citations and the identifiers named beside them.
- The record's entry in the citation guard's covered list, and the three anchor
  entries.
- The roadmap row 14, the registry rows, and the closure record.

### Explicitly out of scope

- Any change to `rust/src/request/resource_budget.rs`,
  `rust/src/deployment.rs`, `rust/src/server/middleware.rs`,
  `rust/src/coordinator/endpoints.rs`, or
  `rust/src/coordinator/semantic.rs`.
- Re-running `rust/tests/server_transport.rs` for a behavior claim; no
  behavior changed.
- The aggregate-refusal-without-a-socket finding, which stays accepted and
  qualified on a memory-budgeted target.
- The deployment-capacity records and the anchor mechanism; the deployment-
  capacity M010 plan owns those.
- Rewriting the record beyond the three cells and the identifiers beside them.

## 6. Required production changes

None. Every edit is a closure record, a guard, and planning state.

**Closure record.** Correct the three citations:
`plans/closure/request-admission-wire/013-status.md:51` cites
`rust/src/deployment.rs:356` and `:367`, naming
`PUBLIC_RAW_BODY_AGGREGATE_BUDGET_BYTES` and
`PUBLIC_RAW_BODY_PER_USER_BUDGET_BYTES`; `:57` cites
`rust/src/request/resource_budget.rs:303`, naming
`impl Drop for RawBodyReservation`. Keep every other cell, sentence, and the
`closed` disposition as they are.

**Guard.** Add `plans/closure/request-admission-wire/013-status.md` to
`CLOSURE_RECORDS` in `tests/tooling/test_closure_record_citations.py`, and
add three `ANCHORS` entries that pin each corrected citation to the symbol
its line must contain. The anchor mechanism may be introduced by the
deployment-capacity M010 plan; this plan appends its entries to the same tuple,
or adds the tuple and its test with the same three entries when the mechanism
is absent. The outcome is identical in either order.

## 7. Ordered work packages

### Work package A — Correct the three citations (records)

Intent: a reviewer who follows a citation reaches the code the record
describes.

Required changes: the three citations and the identifiers named beside them.

Acceptance evidence: each cited line contains the named symbol; the record's
template shape, vocabulary, and closure claims are unchanged; the record still
declares one status and its `closed` disposition.

### Work package B — Hold the record to the guard (tooling)

Intent: the record fails the guard when a citation stops naming its code.

Required changes: the `CLOSURE_RECORDS` entry and the three `ANCHORS`
entries.

Acceptance evidence: the guard passes on the corrected record; a self-test
fails when a citation keeps a valid but wrong line; the focused tooling target
passes.

### Work package C — Roadmap, registry, and closure (planning)

Intent: the control surface states the corrective.

Required changes: add row 14 and the Milestone 014 body to
`plans/subsystems/request-admission-wire-roadmap.md`; update the registry
rows; close through `plans/closure/request-admission-wire/014-status.md`.

Acceptance evidence: the roadmap and registry agree with the plan and the
record; `test_milestone_identifiers` and `test_plan_status_consistency`
pass; the closure record cites the corrected lines.

## 8. Failure, cancellation, restart, contention semantics

The corrective adds no runtime path, task, state, or failure mode. It changes
no refusal, no release, no cancellation path, and no contention behavior; the
budget module is read by this plan and never edited. A citation that cannot
name the code it describes — because the code moved again — stops the plan
rather than being adjusted to a nearby line. The guards are pure file
assertions. Rust tests run serially (`--test-threads=1`).

## 9. Compatibility and migration

No migration, no schema change, no configuration leaf, no protocol change, no
stored state, and no public request shape. The record's edits are factual
corrections and keep `closed`. The guard extension adds no runtime path. The
roadmap and registry rows are the only control surface changes.

## 10. Required tests

- `tests/tooling/test_closure_record_citations.py`: the record is covered,
  the three anchors resolve, and a self-test rejects a valid but wrong line.
- `tests/tooling/test_milestone_identifiers.py` and
  `tests/tooling/test_plan_status_consistency.py`: unchanged behaviour after
  the roadmap and registry edits.
- `rust/tests/server_transport.rs` is not required for a behavior claim, but
  the full matrix still runs it.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/test_closure_record_citations.py -q --tb=short
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

## 12. Documentation updates

- `plans/closure/request-admission-wire/013-status.md` — the three citations
  and the identifiers beside them.
- `plans/subsystems/request-admission-wire-roadmap.md` — row 14 and the
  Milestone 014 body.
- `plans/registry.md` — the M014 rows.
- `CHANGELOG.md` is not touched: no operator-visible behavior changed.

## 13. Acceptance criteria

- The three citations resolve to the aggregate ceiling, the per-user share, and
  the release path, and each cited line contains the symbol the record names.
- The record is held to the citation guard, and the guard fails when a cited
  line stops containing its symbol.
- The record keeps its `closed` disposition, one `Status:` line, and sections
  1 through 12.
- No production behavior changed and no budget, refusal, gate, or release
  semantic moved.
- The roadmap, registry, and closure record agree.

## 14. Stop conditions

Stop and report rather than improvise when: a cited symbol no longer exists or
has been renamed; a correction would need a behavior change or a new test
claim; the record's disposition would have to change; the anchor mechanism's
shape cannot accept an appended entry without reworking the other plan's work;
or the work expands into the budget module, the deployment-capacity records, or
the aggregate-refusal finding.

## 15. Closure evidence required

The closure record must contain: before-and-after citations for the three
corrections; the anchor entries and the guard's passing run; the guard failing
on an injected valid but wrong line; the record's template, vocabulary, and
closure-claim results now that it is covered; the roadmap and registry diffs;
and the statement that no production behavior changed.

## 16. Handoff notes

- Rust tests are serial; do not parallelize the suite.
- Keep the record's `closed` disposition; correct only the three citations
  and the identifiers beside them.
- Never edit `rust/src/request/resource_budget.rs` or
  `rust/src/deployment.rs`; the cited code is the evidence.
- The `artifacts/eggpool-eggfetch-030` submodule is expected to show as
  modified; never stage it.
- The registry and roadmap move in the same commit as the plan status change.
