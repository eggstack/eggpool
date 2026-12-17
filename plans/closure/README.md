# Closure and Verification Records

Evidence-based completion records. A closure record is the gate determining
whether a milestone is complete — not a retrospective summary alone.

## Layout and naming

```text
closure/<subsystem>/NNN-status.md
```

Same milestone number as the source implementation plan.

## Milestone identifier form

`NNN` is local to the subsystem, so this record's milestone is `M<NNN>`
inside the record, inside its plan, and inside its roadmap row. A reference to
another subsystem's milestone names that subsystem: `<subsystem> M<NNN>`, for
example `request-admission-wire M011`. A bare number that belongs to another
subsystem is ambiguous and is rejected by
`tests/tooling/test_milestone_identifiers.py`.

## Requirement claims

A requirement row states what its own cited evidence shows. `pass` means the
evidence supports the whole statement, not a part of it; `partial` means the
evidence supports part of it and the note names the part it does not support;
`fail` means the evidence contradicts it; `not run` means the check did not
run. A row may not state that a change changed nothing when the same change
altered it, and it may not state that a behavior is unchanged where the
evidence shows the behavior changed.

A record may not carry the `closed` disposition while it carries an unresolved
`critical` or `high` finding, or while it names a corrective plan that is
still open. A milestone closed through a later corrective milestone keeps the
disposition it was written with and is recorded as closed in its roadmap's
milestone table instead.

## Required closure-record template

```markdown
# <Subsystem> Milestone NNN — Closure Status

Status: closed | conditionally closed | corrective pass required | blocked

Source implementation plan:

- `plans/implementation/<subsystem>/NNN-...md`

Source subsystem roadmap:

- `plans/subsystems/<subsystem>-roadmap.md#...`

Repository baseline reviewed: `<SHA>`

Implementation commits or pull requests:

- `<SHA>` — summary

## 1. Executive finding

Whether the actual capability/infrastructure boundary is complete and why.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| ... | test, code, migration, docs, runtime output | pass/fail/partial/not run | ... |

## 3. Production implementation evidence

Landed ownership/storage/protocol/runtime/operator changes. Distinguish implemented from planned-but-absent behavior.

## 4. Verification executed

### Commands run

```bash
# exact commands
```

### Results

Pass/fail/timeout/env-block/skipped scope with counts. No concealed partial execution.

## 5. Invariant review

Per source-plan invariant, evidence it remains true.

## 6. Failure and recovery review

Duplicate delivery/idempotency; cancellation races; restart; partial persistence failure; stale generation/lease; contention/resource release; malformed/unauthorized input — as applicable.

## 7. Migration and compatibility review

Schema migration, backward compat, protocol negotiation, config behavior, rollback limits, legacy-path status.

## 8. Security review

Auth enforcement, secret handling, redaction, privilege bounds, DoS bounds, audit behavior — as applicable. Secret-free.

## 9. Documentation and operations

Updated `architecture/` docs, commands, diagnostics, guards, recovery instructions.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| ... | ... | ... | ... |

critical = unsafe to operate; high = core correctness/security incomplete; medium = bounded important gap; low = polish/optional evidence gap.

## 11. Roadmap disposition

One of: milestone closed, next dependency may proceed; conditionally closed with named outstanding evidence; corrective plan required; blocked + reason; roadmap must be revised.

## 12. Registry updates

Changes required in `plans/registry.md` + source roadmap (applied in the same commit).
```

## Closure rules

MUST NOT mark `closed` when: only compilation/formatting verified; required
tests unrun without justified substitute; user-visible capability has only
internal infrastructure; security/migration requirement unimplemented;
`--no-default-features` parity broken; known high-severity defect remains;
closure depends on unrecorded assumptions. MAY mark `conditionally closed`
when production is complete but named external/operational evidence is
unobtainable here — condition, risk, and exact future evidence MUST be
explicit.

## Corrective follow-up

Keep the closure record immutable except factual corrections; create a new
implementation plan under the same subsystem; reference every unclosed
finding; add regression tests/guards; do not reopen unrelated closed scope.
