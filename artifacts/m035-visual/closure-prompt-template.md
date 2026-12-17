You are writing the **closure records** for public-deployment milestones __MILESTONES__ in the EggPool repository.

## Repository

- Path: `/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f`
- Branch `feat/routing-exposure-provider-family-correction` — do NOT change branches.
- Read `AGENTS.md`, then `plans/closure/README.md` (the required template and the closure rules), then `plans/closure/public-deployment/034-status.md` (the worked example to match in voice and structure).

## Files you own (exclusive)

__FILES__

**Do NOT touch any other file** — not the implementation plans, not the roadmaps, not `plans/registry.md`, not the Rust sources, not `tests/`. The integrator owns those.

## Authority

For each milestone __MILESTONES__, read:
- its implementation plan under `plans/implementation/public-deployment/` — especially §4 (the invariants that must not regress), §6 (the required production changes), §10 (the required tests), §12 (the required documentation updates), §13 (the acceptance criteria), §15 (the closure evidence required).
- the applicable decision record(s) under `plans/adrs/`:
  - ADR-0031 `plans/adrs/ADR-0031-a-caller-chosen-statistics-window.md`
  - ADR-0032 `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md`
  - ADR-0033 `plans/adrs/ADR-0033-the-public-model-and-comparison-pages.md`
  - ADR-0034 `plans/adrs/ADR-0034-a-latency-distribution-for-the-thirty-day-window.md`
- `artifacts/m035-visual/surface-design.md` — the resolved window-ownership design.
- `artifacts/m035-visual/seed.sql` and `artifacts/m035-visual/config.toml` — the live-capture fixture.

## The implementation that landed

__IMPLEMENTATION__

## Verification evidence

__VERIFICATION__

## Live capture evidence

__CAPTURE__

## What to write

One closure record per milestone, at `plans/closure/public-deployment/NNN-status.md`, following the template in `plans/closure/README.md` exactly:

```markdown
# Public Deployment Milestone NNN — Closure Status

Status: closed | conditionally closed | corrective pass required | blocked

Source implementation plan:

- `plans/implementation/public-deployment/NNN-....md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-NNN--...`

Repository baseline reviewed: `<SHA>`

Implementation commits or pull requests:

- `<SHA>` — summary
```

Then the twelve numbered sections, each with real content:

1. **Executive finding** — whether the actual capability boundary is complete and why. Say plainly what the milestone does and does not claim.
2. **Requirement-to-evidence matrix** — a table of `| Requirement | Evidence | Result | Notes |` with one row per acceptance criterion from the plan's §13 and per invariant from §4, each row naming the specific test, code path, migration, guard, or captured page that proves it. Result is `pass`, `partial`, `not run`, or `fail`.
3. **Production implementation evidence** — the landed ownership, storage, protocol, runtime, and operator changes, with file paths and line numbers. Distinguish implemented behaviour from planned-but-absent behaviour.
4. **Verification executed** — the exact commands and their real results, including counts. No concealed partial execution. If a command was not run, say so.
5. **Invariant review** — one entry per §4 invariant, with the evidence it remains true.
6. **Failure and recovery review** — refused periods, failed reads, the read budget at capacity, the keyed cache, restart, contention, and malformed input, as applicable to the milestone.
7. **Migration and compatibility review** — the migration set, backward compatibility, the unchanged legacy windows, and the rollback limits.
8. **Security review** — auth enforcement, the disclosure boundary, secret handling, and DoS bounds. Secret-free.
9. **Documentation and operations** — the docs, guards, and operator instructions that changed, and where they live.
10. **Unresolved findings** — a table of `| Severity | Finding | Impact | Required action |`. Say **none** only when there is genuinely nothing. A finding that remains open must be listed with its severity and its exact required action.
11. **Roadmap disposition** — one of the template's dispositions, with the reason.
12. **Registry updates** — the changes applied in `plans/registry.md` and in the source roadmap.

## Rules

- **Do not run any mutating git command.** No `git add`, `git commit`, `git checkout`, `git stash`, `git reset`. The integrator commits.
- Exactly one `Status:` line per record, and it must be one of `closed | conditionally closed | corrective pass required | blocked`.
- Do not begin any other line with `Status:` or `Class:`. A guard reads those lines.
- Every file must end with a single trailing newline and no trailing blank line.
- The record must be **true**. Where the evidence does not show something, write that it was not shown. Do not claim a test passed that was not run, and do not describe a command that was not run.
- `closed` requires the full evidence: the implementation, the tests, the serial workspace suite, strict Clippy in both feature modes, the tooling suite, and the live capture. Use `conditionally closed` only when production is complete but named external evidence is unobtainable here, and name the condition, the risk, and the exact future evidence.
- Write in the voice of `034-status.md`: plain, specific, evidence-first, no marketing.

## Verification you must run before reporting

```bash
uv run python scripts/validate_release_docs.py
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
```

The quick-installer case has a 180 s subprocess timeout and is timing-sensitive under host load: **never run pytest while a cargo build is running**.

## Final report

Report:
1. The files you created, with their byte size and their `Status:` value.
2. For each milestone, the acceptance criteria that are **not** `pass`, and why.
3. The exact commands you ran and their results.
4. Anything you believe is wrong in the implementation or the evidence, and what the record says about it.
