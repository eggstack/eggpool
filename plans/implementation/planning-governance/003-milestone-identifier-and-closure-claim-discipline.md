# Planning Governance Milestone 003 — Milestone identifier and closure-claim discipline

Status: implemented

Repository baseline: `b407ea6c0fae08702f9cf68fe039ce4570d1e70a` (the audited tree, before the corrective set was registered)

Source roadmap:

- `plans/subsystems/planning-governance-roadmap.md#7-milestones`

Long-term requirements:

- `plans/000-long-term-specification.md` — §2 end-state invariants
  (invariants are documented, not improvised)
- `plans/001-terminology-and-domain-model.md` — status and classification
  language
- `plans/002-long-term-roadmap.md` — sustaining work preserves the
  compatibility of the artifacts already published
- `plans/003-planning-process.md` — typed dependencies, closure evidence,
  and corrective-pass rules

Applicable ADRs:

- None required. This milestone owns the planning convention itself and
  changes no runtime behavior, dependency, protocol, storage, or
  authentication boundary.

Primary class: invariant

## 1. Objective

One bounded outcome: the planning artifacts name a milestone unambiguously
and claim only what their evidence supports.

Two defects are in scope. First, a milestone identifier is a local number
inside a subsystem, and the artifacts carry bare numbers across subsystems
for three different milestones at once, so a reader cannot tell which
milestone a sentence is about. Second, a closure record states a requirement
as satisfied where the evidence does not support the whole statement, and
states that a change changed nothing where the change altered it.

## 2. Why this milestone is ready

No hard dependency is open. The governing rules are already written: the
templates own the status vocabularies
(`plans/implementation/README.md`, `plans/subsystems/README.md`,
`plans/closure/README.md`), the closure rules already forbid marking a
milestone `closed` while a known high-severity defect remains
(`plans/closure/README.md`), and two tooling guards already exist
(`tests/tooling/test_plan_status_consistency.py`,
`tests/tooling/test_closure_record_citations.py`). This milestone states the
convention those rules imply, corrects the records that violate it, and adds
the guards that keep it true.

The originating work is the corrective set registered after the audit at
baseline `b407ea6c`:
`plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md`,
`plans/implementation/dashboard/015-console-cache-read-share-unification.md`,
`plans/implementation/operations-cli/004-operator-cost-repricing-convention-boundary.md`,
and this milestone. The audit report is the evidence this milestone is written
against; the findings it carried are the ones the two work packages below
address.

## 3. Current implementation evidence

**One commit is described by a range that names three milestones, and the
middle number belongs to another subsystem.** The implementation commit
`ef9e8975` carries the routing-selection M010 change set, the
request-admission-wire M011 change set, and the coordinator-lifecycle M001
change set. Three committed places describe that single commit as "the M010
to M012 corrective implementation"
(`plans/closure/routing-selection/010-status.md:17`,
`plans/closure/request-admission-wire/011-status.md:17`,
`plans/closure/coordinator-lifecycle/001-status.md:17`), and a fourth place
calls the coordinator-lifecycle milestone itself "M012"
(`plans/closure/coordinator-lifecycle/001-status.md:52`). The
coordinator-lifecycle subsystem owns no milestone 012; its milestone is
`coordinator-lifecycle M001`. The bare number is
already ambiguous in the repository: the literal `public-deployment M013`
belongs to the public
deployment subsystem (`plans/closure/public-deployment/013-status.md:1`),
while a reader who was told "M013" could equally mean the coordinator
lifecycle milestone that the session audited.

**The tooling guard repeats the same label.** The closure-citation guard
describes the three audited records as "the records written by the M010, M011,
and M012 corrective milestones"
(`tests/tooling/test_closure_record_citations.py:10`), so the guard's own
prose points a reader at a milestone number that does not exist in the
subsystem the third record belongs to.

**A closure record claims a behavior is unchanged where the same commit
changed it.** The coordinator-lifecycle closure record carries the
requirement "Existing header filtering, streaming commit point, and native
byte-identity remain unchanged" with the result `pass`
(`plans/closure/coordinator-lifecycle/001-status.md:32`). The same commit
changed the header filter: `content-encoding` was removed from the internal
header list, so a native identity claim is preserved instead of being
stripped, and the filter's signature and return type changed
(`rust/src/coordinator/finite.rs:2744`-`:2800`). What the row means by
"existing header filtering" is not what its own note says it means.

**A closure record claims a console agreement the console does not have.**
The request-admission-wire closure record carries the requirement "Public
cache-read share uses canonical prompt tokens, and the dashboard uses the
shared projection" with the result `pass`
(`plans/closure/request-admission-wire/011-status.md:38`). The shared
projection is used by the cache page's share
(`rust/src/db/repositories.rs:1019`-`:1022`), but the per-account and
per-model tables compute their own ratio in SQL
(`rust/src/db/repositories.rs:1085`,
`rust/src/db/repositories.rs:1154`) and the overview page computes a third
one in Rust
(`rust/src/server/dashboard/render/overview.rs:647`-`:656`), so the
console does not publish one shared projection. The record's executive finding
repeats the claim
(`plans/closure/request-admission-wire/011-status.md:30`).

**A closure record states that a change changed nothing where it changed a
name.** The record says the reformat of four tooling test files "changes no
assertion, test name, or expectation"
(`plans/closure/request-admission-wire/011-status.md:180`), and one of
those files had a test renamed
(`tests/tooling/test_member_client_configuration.py:133`).

**The existing guards do not cover either defect.** The plan-status guard
checks that a closed milestone does not advertise an in-flight status
(`tests/tooling/test_plan_status_consistency.py`) and the closure-citation
guard checks citation resolution, record shape, and the section vocabularies
(`tests/tooling/test_closure_record_citations.py`). Neither reads the
content of a requirement row against the diff of the commit it describes, and
neither resolves a milestone identifier against the subsystem it belongs to.

**Why the original verification did not find this.** The closure-record guard
checks a record's shape, its section vocabularies, and that every citation
resolves, and the plan-status guard checks that a closed milestone does not
advertise an in-flight status. Neither reads the content of a requirement row
against the diff of the commit it describes, and neither resolves a milestone
identifier against the subsystem it belongs to. The identifier collision was
invisible to review because the three closure records were written in one
session and read as a set, so the range read as one milestone's history
rather than as three.

## 4. Invariants that must not regress

- Flat legacy plans (`001-*`…`250-*`) remain untouched and immutable.
- The canonical plans (`000`–`003`) change only by explicit architecture
  decision or user direction.
- A closure record stays immutable except for factual corrections.
- The status vocabularies stay exactly as the templates declare them, and
  the vocabulary is derived from the templates rather than duplicated in a
  guard.
- One plan states one status; one closure record states one disposition.
- A closure record that names a corrective plan does not keep the
  `closed` disposition while a high-severity defect is open.
- A milestone that is closed through a later corrective milestone keeps its
  own record and is recorded as closed in its roadmap's milestone table.
- No milestone identifier in the planning tree names a milestone that does
  not exist in the subsystem the sentence is about.
- No runtime, configuration, dependency, protocol, storage, or
  authentication behavior changes.

## 5. Scope

### In scope

- The canonical milestone identifier form, and where it is stated.
- The committed places that carry an ambiguous or wrong milestone label.
- The requirement rows and sentences in the audited closure records that
  claim more than their evidence supports.
- The tooling guards that keep identifiers unambiguous and closure claims
  supported.

### Explicitly out of scope

- The wire kernel's Anthropic streaming validation and the total-token rule:
  corrected by
  `plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md`.
- The console cache-read share: corrected by
  `plans/implementation/dashboard/015-console-cache-read-share-unification.md`.
- The operator cost re-pricing convention boundary: corrected by
  `plans/implementation/operations-cli/004-operator-cost-repricing-convention-boundary.md`.
- The closure records of milestones outside the audited set. They are not
  reopened, and the new guards must not fail on them without a review.
- Any change to the runtime, the schema, the configuration, or a dependency.

## 6. Required production changes

- `plans/implementation/README.md`, `plans/closure/README.md`,
  `plans/subsystems/README.md`: state the canonical milestone identifier
  form — a milestone is identified by its subsystem and its local number, and
  a cross-reference names the subsystem it points at.
- `plans/README.md` and the `plan` skill
  (`.opencode/skills/plan/SKILL.md`): the convention is described where an
  agent reads the hierarchy.
- `plans/closure/routing-selection/010-status.md`,
  `plans/closure/request-admission-wire/011-status.md`,
  `plans/closure/coordinator-lifecycle/001-status.md`: the committed
  places that describe the shared implementation commit name the milestones
  it carries, and the places that call the coordinator-lifecycle milestone
  "M012" are corrected.
- `tests/tooling/test_closure_record_citations.py`: the guard's own
  description of the records it covers names the subsystem each record
  belongs to.
- `plans/closure/coordinator-lifecycle/001-status.md` and
  `plans/closure/request-admission-wire/011-status.md`: the requirement
  rows and sentences that claim more than their evidence supports are
  corrected, so each row states what the cited evidence shows. The
  corrections the audit named for these two records were applied in the
  change set that registered the corrective set, and this milestone carries
  the systematic sweep over the remaining rows plus the durable rule.
- `tests/tooling/`: a new guard resolves every milestone identifier in the
  planning tree against the subsystem it is used in, and a second rule
  rejects a `closed` closure record that carries a high or critical
  unresolved finding or that names a corrective plan.
- `plans/registry.md`, `plans/subsystems/*-roadmap.md`: the registry and
  roadmap rows must stay truthful while a corrective pass is open, which is
  what the second guard rule reads.

## 7. Ordered work packages

### Work package A — One canonical milestone identifier

Intent: a milestone identifier names exactly one milestone.

Required changes:

- State the canonical form in the three templates and in the plan skill: a
  milestone is identified by its subsystem and its local number; a bare local
  number is valid only inside the document that owns that milestone; a
  cross-reference names the subsystem.
- Correct the committed places that use a bare number across subsystems,
  including the guard's own prose.
- The audit's ambiguity is removed: the repository has one public-deployment
  M013 and one coordinator-lifecycle M001, and no artifact calls either of
  them by the other's number.

Acceptance evidence:

- No artifact in the planning tree contains an unqualified milestone number
  that does not belong to the artifact's own milestone.
- The guard fails on a deliberate violation and passes on the corrected tree.
- The public-deployment M013 and the coordinator-lifecycle M001 are each
  referred to by their own subsystem and number.

### Work package B — A closure claim states what the evidence shows

Intent: a requirement row is checkable against the evidence it cites.

Required changes:

- The change set that registered the corrective set corrected the requirement
  row that claimed the header filtering was unchanged where the same commit
  changed it, the requirement row that claimed the dashboard uses the shared
  projection, and the sentence that stated the reformat changed no test name.
  This milestone carries the rule and the sweep, not those three edits.
- Apply the same discipline to every remaining requirement row of the three
  audited records: the result cell states `pass`, `partial`, `fail`, or
  `not run` truthfully, and the note names the evidence.
- State the rule where a record is written, so a future closure record does
  not need the audit to find the discrepancy.

Acceptance evidence:

- Every requirement row of the three audited records is checkable against
  the cited evidence, and no row reads `pass` where its evidence contradicts
  it.
- The second guard rule rejects a `closed` record carrying a high or
  critical finding, and rejects a `closed` record that names a corrective
  plan.

## 8. Failure, cancellation, restart, contention semantics

This milestone changes documents and two tooling guards. It has no runtime
failure, cancellation, restart, or contention surface. The guards are
deterministic and read the repository tree; a guard that cannot resolve a
file it expects fails with the path it could not resolve rather than passing
quietly. A guard must not fail on a defect it cannot attribute: when a
finding cannot be attributed to one milestone, the guard reports the
location and the guard stays green until the finding is dispositioned.

## 9. Compatibility and migration

No runtime, schema, configuration, protocol, or dependency change. No plan,
roadmap, or closure record outside the audited set is rewritten. The new
guards must pass on the whole planning tree, not only on the records they
were written for; a guard that fails on an unrelated historical record must
be narrowed to the rule it owns, or the finding must be dispositioned as a
separate recorded item.

## 10. Required tests

- `tests/tooling/test_milestone_identifiers.py`: the new identifier guard,
  with a test that a deliberate ambiguous identifier fails the guard and one
  that the corrected tree passes.
- `tests/tooling/test_closure_record_citations.py`: the existing guard,
  extended with the rule that a `closed` record may not carry a high or
  critical unresolved finding and may not name a corrective plan, each with
  a deliberate violation that fails.
- `tests/tooling/test_plan_status_consistency.py`: unchanged and still
  green.
- The full tooling suite stays green:
  `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`.
- `uv run ruff format --check scripts/ tests/tooling/` and
  `uv run ruff check scripts/ tests/tooling/` pass, and
  `uv run pyright scripts/` passes.
- `uv run python scripts/validate_release_docs.py` passes.

## 11. Required verification commands

```bash
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

Do not claim commands not actually run in the closure record.

## 12. Documentation updates

- `plans/implementation/README.md`, `plans/closure/README.md`,
  `plans/subsystems/README.md`, `plans/README.md`: the identifier
  convention.
- `.opencode/skills/plan/SKILL.md`: the identifier convention and the
  closure-claim rule, where an agent reads the hierarchy.
- `CHANGELOG.md`: the planning convention correction.
- `plans/subsystems/planning-governance-roadmap.md` and
  `plans/registry.md`: the M003 rows, applied in the same commit as the
  implementation.

## 13. Acceptance criteria

- No artifact in the planning tree names a milestone by a number that does
  not belong to the milestone the sentence is about.
- The three audited closure records state, row by row, what their cited
  evidence shows, and the rows the audit contradicted no longer read
  `pass`.
- A `closed` closure record that carries a high or critical unresolved
  finding, or that names a corrective plan, fails a tooling guard.
- The status vocabularies, the template shapes, and the existing guards are
  unchanged.
- No runtime, configuration, dependency, protocol, storage, or authentication
  behavior changed, and no plan, roadmap, or closure record outside the
  audited set was rewritten.

## 14. Stop conditions

Stop and report rather than improvise when: the identifier convention cannot
be stated without changing a template's status vocabulary; the new guards
cannot pass on the whole planning tree without rewriting a historical record
outside the audited set; a closure claim's correct wording would require
re-running the milestone it describes; the corrections would require a
runtime, schema, configuration, or dependency change; or the work expands
into the wire kernel, the console, or the operator pricing path.

## 15. Closure evidence required

The closure record must carry: the exact implementation commit; the
requirement-to-evidence matrix mapping work packages A and B to the guards and
corrected rows that pin them; the commands above with their results, labelled
local or CI; the deliberate-violation demonstration for each new guard,
shown failing at the single point the guard claims; the invariant, security,
migration, and failure reviews; the documentation evidence; the
severity-tagged unresolved findings; the disposition; and the registry and
roadmap updates applied in the same commit.

## 16. Handoff notes

- The three audited closure records are the evidence base for this
  milestone. Their corrections are factual corrections, which the closure
  rules permit; anything else in them stays as it was written.
- The new guards must be written so that a defect they cannot attribute
  fails as an unattributed finding rather than as a green run.
- The repository already contains one `public-deployment M013` in another
  subsystem. Any guard
  that resolves milestone numbers must resolve them per subsystem.
- Do not touch the wire kernel, the console, or the operator pricing path
  here; each belongs to its own corrective milestone.
