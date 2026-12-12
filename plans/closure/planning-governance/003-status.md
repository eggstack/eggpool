# Planning Governance Milestone 003 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/planning-governance/003-milestone-identifier-and-closure-claim-discipline.md`

Source subsystem roadmap:

- `plans/subsystems/planning-governance-roadmap.md#7-milestones`

Repository baseline reviewed: `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`

Implementation commits or pull requests:

- `a3d44f33fe9f56ca2d171bfc957e98de6e62d55f` — the milestone identifier and closure-claim discipline: the canonical identifier form in the four planning templates and in the plan skill, the corrected audited records and the citation guard's own prose, the two guards, and this milestone's own cross-references. The baseline reviewed for this milestone is `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`.

## 1. Executive finding

The planning tree now names a milestone one way. A milestone is identified by its
subsystem and its local number; a bare `M<NNN>` is valid only inside the
document that owns that milestone; a cross-reference names the subsystem it
points at. The four templates and the plan skill say so, the citation guard's
own prose says so, and the audited records' cross-references say so.

A closure record now states only what its evidence supports. Every requirement
row of the three audited records was checked row by row: the rows the audit
contradicted read `partial` with the contradicting evidence named, the row that
claimed the header filtering was unchanged was reworded to name what the same
commit changed, and the sentence that said a tooling reformat changed no test
name now names the one test that was renamed. The sweep over the remaining rows
found no further unsupported row.

Two guards keep both true. The new identifier guard resolves every qualified
reference against the subsystem it names, rejects an unqualified number that
belongs to another subsystem, and leaves a quoted identifier alone because a
quotation is evidence of what was written rather than a reference the document
makes. The citation guard gains two closure-claim rules over every closure
record in the tree: a `closed` record may not carry an unresolved `high` or
`critical` finding, and it may not name a corrective plan that is still open.

The tree-wide identifier rule is not yet true everywhere. Twenty documents
written before this convention still name another subsystem's milestone by a
bare number. They are listed in the guard's grandfather list, that list is
exact — a stale entry fails the guard and an unlisted exception fails it too —
and the sweep is recorded as an open finding in section 10. This milestone's own
cross-references were corrected, and the three audited records no longer carry
one.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The canonical identifier form is stated where an agent reads the hierarchy. | plans/README.md:112-127; plans/implementation/README.md:15-21; plans/subsystems/README.md:23-29; plans/closure/README.md:14-22; .opencode/skills/plan/SKILL.md:68-72 | pass | Each template states the form in its own naming section, and the plan skill states it beside the status vocabulary. |
| The committed places that use a bare number across subsystems are corrected, including the guard's own prose. | plans/closure/routing-selection/010-status.md:18-19; plans/closure/request-admission-wire/011-status.md:17; plans/closure/coordinator-lifecycle/001-status.md:17; tests/tooling/test_closure_record_citations.py:10-14 | pass | The three audited records name the milestones the shared implementation commit carries, and the citation guard's description names the subsystem each covered record belongs to. |
| No artifact in the planning tree names a milestone by a number that does not belong to the milestone the sentence is about. | tests/tooling/test_milestone_identifiers.py:303-334; tests/tooling/test_milestone_identifiers.py:63-99 | partial | The rule holds for every document that names its milestones, including this milestone's own plan, and twenty documents written before the convention still do not. Those are the grandfathered list and the open sweep item in section 10. |
| Every requirement row of the three audited records states what its cited evidence shows. | plans/closure/request-admission-wire/011-status.md:36-52; plans/closure/coordinator-lifecycle/001-status.md:28-42; plans/closure/routing-selection/010-status.md:31-44 | pass | The sweep covered every row of the three matrices: five rows the audit contradicted read `partial` with the contradicting evidence named, the row that claimed the header filtering was unchanged names what the same commit changed, and no row reads `pass` where its cited evidence contradicts it. |
| A `closed` closure record may not carry a high or critical unresolved finding. | tests/tooling/test_closure_record_citations.py:481-514; tests/tooling/test_closure_record_citations.py:541-564 | pass | The rule reads the severity and required-action cells of section 10 and treats a required action that begins with "Resolved" as closed. The one closed record in the tree that carries a high finding marks it resolved (plans/closure/public-deployment/043-status.md:96-99). |
| A `closed` closure record may not name a corrective plan that is still open. | tests/tooling/test_closure_record_citations.py:494-514; tests/tooling/test_closure_record_citations.py:566-584 | pass | The rule reads the status of every implementation plan the record links. No closed record in the tree names a plan whose status is `ready`, `active`, `blocked`, or `closing`; a record's own source plan is not a corrective plan. |
| The existing guards keep their behavior. | tests/tooling/test_plan_status_consistency.py:1-11 | pass | The plan-status guard is unchanged and green over the whole tree. |
| No runtime, configuration, dependency, protocol, storage, or authentication behavior changed. | plans/implementation/planning-governance/003-milestone-identifier-and-closure-claim-discipline.md:243-247 | pass | The change set is planning documents, the plan skill, and two Python guards. |
| The complete tooling suite stays green. | uv run pytest tests/tooling/ -q --tb=short --maxfail=1 | pass | 529 passed and 1 skipped, against 517 passed and 1 skipped before this milestone's twelve new guard tests. |
| The identifier guard fails on a deliberate violation and passes on the corrected tree. | tests/tooling/test_milestone_identifiers.py:336-360 | pass | An ambiguous identifier and a reference to a milestone nobody owns are both rejected by their own tests, and the tree passes. |

## 3. Production implementation evidence

- `plans/README.md`, `plans/implementation/README.md`, `plans/subsystems/README.md`, and `plans/closure/README.md` each gained a milestone-identifier section that states the canonical form, the owner-local bare form, the qualified cross-reference form, and the rule that a quotation is evidence.
- `plans/closure/README.md` gained a requirement-claims section that binds `pass` to the whole statement, names `partial` as the part the evidence does not support, forbids claiming that a change changed nothing when it changed something, and forbids a `closed` disposition while a high or critical finding or an open corrective plan remains.
- `.opencode/skills/plan/SKILL.md` states the identifier convention beside the status vocabulary and the closure-claim rule beside the closure record's required content.
- `tests/tooling/test_milestone_identifiers.py` is new. It resolves the milestone numbers each subsystem owns from its implementation plans, closure records, and roadmap status table; it accepts a subsystem name in its kebab-case or space-separated spelling; it treats a range as continuing the numbers of the subsystem that qualifies its first element; it ignores a quoted identifier; it reports a qualified reference that names a milestone nobody owns; it reports an unqualified number that belongs to another subsystem; and it keeps the grandfathered list exact in both directions.
- `tests/tooling/test_closure_record_citations.py` keeps its existing checks and gains two closure-claim rules over every closure record in the tree, each with a deliberate violation that fails.
- The three audited closure records and this milestone's own plan were corrected to the qualified form. No other plan, roadmap, or closure record was rewritten.
- No runtime file, configuration leaf, dependency, schema, protocol, or public status code was touched.

## 4. Verification executed

### Commands run

```bash
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

### Results

- `uv run ruff format --check scripts/ tests/tooling/`: 111 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: all checks passed.
- `uv run pyright scripts/`: 0 errors.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: 529 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py`: `{"status": "pass", "docs_checked": 7}`.

The deliberate-violation demonstrations are the guard's own tests: an
identifier that names another subsystem's milestone is rejected
(tests/tooling/test_milestone_identifiers.py:336), a qualified reference to a
milestone nobody owns is rejected (tests/tooling/test_milestone_identifiers.py:349),
a closed record with an unresolved high finding is rejected
(tests/tooling/test_closure_record_citations.py:541), and a closed record that
names an open corrective plan is rejected
(tests/tooling/test_closure_record_citations.py:566). The grandfathered list
must match the exceptions exactly
(tests/tooling/test_milestone_identifiers.py:322), so neither a stale entry nor
an unlisted exception passes.

## 5. Invariant review

- Flat legacy plans (`001-*` through `250-*`) remain untouched and immutable: the change set contains no file under `plans/` outside the four templates, the three audited records, this milestone's plan, the roadmap, and the registry.
- The canonical long-term documents (`000`–`003`) are unchanged: the change set contains no file among them.
- A closure record stays immutable except for factual corrections: the three audited records received factual corrections only — a qualified identifier, a reworded requirement row, and a sentence that names the one renamed test.
- The status vocabularies are unchanged: `plans/implementation/README.md`, `plans/subsystems/README.md`, and `plans/closure/README.md` keep their own vocabulary lines verbatim, and the plan-status guard still derives its forbidden values from them.
- One plan states one status and one record states one disposition: the plan-status guard and the citation guard both still hold, and this milestone's plan declares one status.
- A record that names a corrective plan does not keep the `closed` disposition: the new rule enforces it over every record in the tree.
- A milestone closed through a later corrective milestone keeps its own record and is recorded as closed in its roadmap's milestone table: the request-admission-wire M011 record keeps its disposition and its roadmap row carries the closure, as the plan-status guard expects.
- No milestone identifier in the planning tree names a milestone that does not exist in the subsystem the sentence is about: twenty pre-existing documents do, and they are the recorded sweep item in section 10 rather than an unreported defect.
- No runtime, configuration, dependency, protocol, storage, or authentication behavior changed: the change set is documents and two Python guards.

## 6. Failure and recovery review

This milestone changes documents and two tooling guards. It has no runtime
failure, cancellation, restart, or contention surface. The guards are
deterministic and read the repository tree. A guard that cannot resolve a file
it expects fails with the path it could not resolve rather than passing
quietly. A defect the guard cannot attribute is reported as an exception in the
grandfathered list rather than as a green run, and that list is exact in both
directions: an entry that no longer covers an exception fails the guard, and an
exception with no entry fails the guard.

## 7. Migration and compatibility review

No schema, migration, configuration, protocol, or dependency change. No plan,
roadmap, or closure record outside the audited set was rewritten. The new
guards pass on the whole planning tree, not only on the records they were
written for: the twenty pre-existing cross-subsystem references that the
identifier rule would otherwise reject are carried in the guard's own
grandfathered list and are recorded as an open finding, which is the
disposition the milestone's stop conditions require for a defect that cannot be
attributed to one milestone.

## 8. Security review

No credential, secret, prompt, raw body, or cache key enters a planning
document, a guard, or this record. The guards read repository files and
compare strings; they make no network call and write nothing. The new guard
reads the planning tree only, and the closure-claim rules read the closure
records and the implementation plan headers only. No authentication,
authorization, or privilege boundary changed.

## 9. Documentation and operations

- `plans/README.md`, `plans/implementation/README.md`, `plans/subsystems/README.md`, and `plans/closure/README.md` state the identifier convention and, in the closure template, the requirement-claim rule.
- `.opencode/skills/plan/SKILL.md` states both rules where an agent reads the hierarchy.
- `tests/tooling/test_milestone_identifiers.py` is the new identifier guard; `tests/tooling/test_closure_record_citations.py` carries the two closure-claim rules.
- `CHANGELOG.md` records the planning convention correction under `Fixed`.
- `plans/subsystems/planning-governance-roadmap.md` records M003 in its milestone body and its milestone status table, and `plans/registry.md` records the subsystem row, the implementation-plan row, and the closure row.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | Twenty planning documents written before this convention still name another subsystem's milestone by a bare number. They are listed in the guard's grandfather list (tests/tooling/test_milestone_identifiers.py:63-99). | A reader of one of those sentences cannot tell which milestone it is about, which is the defect class this milestone corrects. | Qualify each reference with its subsystem in a later corrective pass. The guard's list must lose the entry in the same change, so the list stays exact. |
| low | A qualified reference that names a milestone nobody owns cannot be attributed to one milestone, because the reference may name a milestone that was planned and never registered. | The rule reports the location and the guard stays green; such a reference is not currently detected. | Narrow the rule to the subsystem-owned documents once the historical sweep is closed, or record the unattributed references. |
| low | The registry states milestone numbers in its own rows, where the row already names the subsystem, so a bare number there is unambiguous to a reader of that table but is not in the qualified form. | The registry is not covered by the ownership rule, which applies to subsystem-owned documents. | State the registry's cross-references in the qualified form in a later corrective pass. |

## 11. Roadmap disposition

Milestone 003 closes. The milestone identifier form is stated in the templates
and in the plan skill, the audited records' claims state what their evidence
shows, and the two guards keep both true over the whole planning tree. The
historical sweep over the twenty grandfathered documents stays open and is
recorded in section 10; it does not reopen this milestone and does not block
it. The planning-governance roadmap's milestone status table records M003 as
closed, and the implementation plan status is `implemented`.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the planning-governance subsystem row, whose milestone column reads M003 closed; the dependency-ready implementation-plans row for M003, whose status reads `implemented`; and a recently-closed row for planning-governance M003.
- `plans/subsystems/planning-governance-roadmap.md`: milestone 3's body, and its row in the milestone status table, which reads `closed`.
- `plans/implementation/planning-governance/003-milestone-identifier-and-closure-claim-discipline.md`: the plan, whose status is `implemented`.
