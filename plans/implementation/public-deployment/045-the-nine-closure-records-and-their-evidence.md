# Public deployment Milestone 045 — The nine closure records and their evidence

Status: implemented

Repository baseline: `274193fd`

Corrective pass over:

- `plans/implementation/public-deployment/035-a-caller-chosen-statistics-window.md` and `plans/closure/public-deployment/035-status.md`
- `plans/implementation/public-deployment/036-unique-users-and-weekly-retention.md` and `plans/closure/public-deployment/036-status.md`
- `plans/implementation/public-deployment/037-market-share-by-provider.md` and `plans/closure/public-deployment/037-status.md`
- `plans/implementation/public-deployment/038-market-share-by-model-author.md` and `plans/closure/public-deployment/038-status.md`
- `plans/implementation/public-deployment/039-cost-per-session.md` and `plans/closure/public-deployment/039-status.md`
- `plans/implementation/public-deployment/040-a-geographic-breakdown.md` and `plans/closure/public-deployment/040-status.md`
- `plans/implementation/public-deployment/041-benchmark-scores.md` and `plans/closure/public-deployment/041-status.md`
- `plans/implementation/public-deployment/042-per-model-and-comparison-pages.md` and `plans/closure/public-deployment/042-status.md`
- `plans/implementation/public-deployment/043-a-percentile-over-the-thirty-day-window.md` and `plans/closure/public-deployment/043-status.md`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-45--the-nine-closure-records-and-their-evidence`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- None required. This milestone corrects records that restate decisions; it decides nothing and changes no accepted record.

Primary class: polish

## 1. Objective

Make the nine closure records of milestones 35 through 43 verifiable by a
reader who has only the repository.

Four defect classes are in scope.

1. **Three citations point at the wrong construct.** A reader following the
   evidence to the line it names lands on a different test or a different
   renderer than the row claims.
2. **Fifteen evidence citations name a path outside the repository.** A record
   may state what it observed, but it may not make a reader chase a file that
   the repository does not carry.
3. **Two records contradict themselves about what was executed.** Each states in
   one section that the full suite ran and in another that it was not rerun.
4. **Two records use a result and a severity outside the prescribed
   vocabulary.** A strict reader of `plans/closure/README.md` cannot read those
   cells.

The records' dispositions stay `closed`. Nothing here reopens closed scope.

## 2. Why this milestone is ready

Milestones 35 through 43 are closed and their implementation is landed. The
defects are in the records, not in the code, so no implementation dependency is
outstanding and no decision is outstanding. The closure rules permit a factual
correction to a closure record and require a corrective plan under the same
subsystem for everything else.

## 3. Current implementation evidence

**The three drifted citations.**

- `plans/closure/public-deployment/035-status.md:37` (section 2) and `:89`
  (section 9) cite `rust/tests/public_site_stats_period.rs:944-969` as the
  refused-period test. That range is
  `an_open_ended_quantile_is_published_as_a_lower_bound`; the refusal test is
  `invalid_period_queries_are_refused_without_publishing_figures`, which begins
  at `:1008`.
- `plans/closure/public-deployment/036-status.md:36` (section 2) and `:88`
  (section 8) cite `rust/src/server/public_site.rs:2480-2486` and `:2482-2489`
  as the member-count render. Those lines are the estimated-latency panel and
  the open-band floor note; `render_period_members` begins at `:2498`.
- `plans/closure/public-deployment/037-status.md:41` (section 5) cites
  `rust/src/server/public_site.rs:2531-2543` as the provider-share grouped
  state. That range is the author-share table;
  `render_period_provider_shares` begins at `:2549`.

**The fifteen out-of-repository citations.**

- `/tmp/m043-closure-evidence.md` — `035-status.md:39`, `:40`, `:70`;
  `036-status.md:68`.
- `artifacts/m035-visual/` — `037-status.md:65-66`; `038-status.md:38`,
  `:66-67`, `:94`; `042-status.md:32`, `:60-62`; `043-status.md:62`.

  None of these paths is tracked: `git ls-files artifacts/m035-visual` returns
  nothing, and `/tmp` is not part of any change set. The records' own plan
  (milestone 43) already states that the untracked `artifacts/` tree is a
  development artefact and is never part of a change set, so the records
  contradict the plan they close.

**The two self-contradictions.**

- `035-status.md:46-84` (section 4) lists the full serial workspace suite and
  `scripts/validate_release_docs.py` among the commands run, and reports 1,780
  tests with 0 failures and 2 ignored across 117 test binaries.
  `035-status.md:100` (section 7) says "The broader workspace test suite was
  reported green in the shared evidence brief, but was not independently rerun
  here." `035-status.md:108` (section 9) says the release-document validation
  "was not rerun here".
- `036-status.md:46-60` (section 4) lists the same commands.
  `036-status.md:98` (section 7) says the full serial workspace suite "was not
  rerun in this session", and `036-status.md:106` (section 9) says the
  release-document validation "was not rerun in this session".

**The two vocabulary deviations.**

- `035-status.md:38` (section 2) carries the result "pass, with low finding".
  `plans/closure/README.md:43` prescribes `pass/fail/partial/not run`.
- `035-status.md:112` (section 10) and `036-status.md` section 10 carry the
  severity "None" and "—". `plans/closure/README.md:87` prescribes
  `critical/high/medium/low`.

**Why the verification missed all of it.** The closure pass verified the code
and the served markup; it did not verify that a citation resolves, that a cited
path is in the repository, that two sections of one record agree, or that a
cell uses the template's vocabulary. Nothing in the tooling suite checked any
of those, and the record was written by three agents in parallel from a shared
brief, so a drifted line number and a stale sentence survived the merge of
three drafts.

## 4. Invariants that must not regress

- A closure record stays immutable except for factual corrections. No record's
  disposition, requirement row, invariant review, or roadmap disposition
  changes, and no closed scope is reopened.
- The nine records keep their twelve sections in order, exactly one
  `Status:` line, and no `Class:` line.
- Every correction is a correction of a fact: a citation that names a construct
  must name the construct it claims, an execution account must be the one that
  happened, and a cell must carry a value the template defines.
- No accepted ADR is rewritten and no plan's status changes. The plans for
  milestones 35 through 43 stay `implemented` and their roadmap rows stay
  `closed`.
- The registry's rows for the nine milestones keep naming the implementation
  commits `6371f876` and, for milestone 43, `22ba1a4c`.
- No closure record cites a path outside the repository after this milestone.

## 5. Scope

### In scope

- The nine closure records under `plans/closure/public-deployment/`.
- The tooling guard that checks a closure record's citations and paths.
- The registry rows and paragraphs this milestone's registration and closure
  update.

### Explicitly out of scope

- The implementation the nine records describe. Nothing in the runtime changes.
- The plans, the roadmap's milestone bodies, and the accepted decision records.
- The other two corrective milestones: the statistics documentation, and the
  author map's cache identity.
- Every closure record outside `plans/closure/public-deployment/`. A
  repository-wide citation sweep is deferred work, named in section 7, because
  its findings are unknown and unbounded and must not be smuggled into this
  milestone's evidence.

## 6. Required production changes

**The drifted citations.** Repoint the three ranges at the constructs the rows
claim, and re-verify every other `path:line` citation in the nine records
against the current files. A citation is a claim about a location; a claim
that cannot be checked is not evidence.

**The out-of-repository evidence.** Replace each citation of a `/tmp` path or
an `artifacts/` capture with the in-repository evidence that supports the same
statement, and state the capture as a local observation that was not retained,
with the date it was taken. The records may keep saying that a rebuilt instance
was captured and what the capture showed; they may not cite a file a reader
cannot open. Where the capture is the only evidence for a claim, the claim
names the in-repository assertion that also carries it — the Rust integration
target, the tooling guard, or the served-markup assertion — and the capture is
described rather than cited.

**The execution account.** Each of the two records states one account of what
ran, and every section agrees with it. The account names the commands, their
results, and which of them were first-hand in the closure session and which
were inherited from the shared brief. A record that cannot say which of the two
it was must say so plainly rather than assert either.

**The vocabulary.** Result cells carry `pass`, `fail`, `partial`, or
`not run`, and a qualified result moves its qualification into the notes
column or section 10. Severity cells carry `critical`, `high`, `medium`, or
`low`; a record with no outstanding finding says so in the section's prose
and uses the severity of the finding it actually closes, which for both records
is the low-severity cache-isolation finding already described.

**The milestone 38 finding.** Milestone 38's section 10 currently reports no
outstanding finding. The author-map cache staleness this review found is an
unclosed finding against that milestone, so this milestone records it with its
severity, its impact, and a required action naming the corrective milestone
that owns it. Milestone 38's disposition stays `closed`; the finding is open
and its owner is named.

**The guard.** One tooling guard reads the nine records, extracts every
`path:line` and `path:line-line` citation, and asserts each resolves inside
the cited file. The same guard asserts that no record cites a path that is not
inside the repository. The guard is shown failing against a deliberately
mislabelled citation and against a deliberately absolute path.

**The amendment's own record.** An amended closure record states that it was
amended, in the section the correction touches, so a later reader can tell an
original statement from a corrected one. Because a record cannot name the
commit that amends it, the amendment is followed by a second commit that names
it, exactly as the repository did for milestone 34's implementation commit.

## 7. Ordered work packages

### Work package A — The drifted citations

Intent: make every citation name the construct it claims.

Required changes: repoint the three ranges named in section 3; re-verify every
other citation in the nine records against the current files; correct any
other citation found to be wrong.

Acceptance evidence: the guard from work package E passes over all nine
records.

### Work package B — The out-of-repository evidence

Intent: make every evidence claim retrievable from the repository.

Required changes: replace the fifteen citations named in section 3 with
in-repository evidence and an honest description of the local capture;
introduce no new out-of-repository path.

Acceptance evidence: the guard's path check passes, and a reader of any one
record can follow each evidence cell to something the repository carries.

### Work package C — The execution account

Intent: make each record tell one story about what ran.

Required changes: reconcile sections 4, 7, and 9 of `035-status.md` and
`036-status.md` into one account each; remove the sentence that contradicts
the account.

Acceptance evidence: no section of either record contradicts another, and every
command the record lists as run has a result beside it.

### Work package D — The vocabulary and the milestone 38 finding

Intent: put every cell in the template's own vocabulary and record the finding
that milestone 38 still owes.

Required changes: the result and severity cells named in section 3; the
milestone 38 section 10 entry for the cache staleness, naming this milestone's
sibling corrective milestone as its owner.

Acceptance evidence: every result and severity cell in the nine records uses a
prescribed value, and milestone 38's section 10 names the open finding and its
owner.

### Work package E — The guard

Intent: stop the four defect classes from recurring.

Required changes: one tooling guard over the nine records, asserting that every
citation resolves and that no cited path leaves the repository; shown failing
against a deliberate violation of each rule.

Acceptance evidence: the guard passes over the corrected records and fails
against both known-bad samples.

### Work package F — The registration

Intent: keep the roadmap and the registry truthful.

Required changes: this plan's registration is already recorded. The closure
record's section 12 names the registry rows this milestone's completion
updates, and the follow-up commit names the amendment commit in the nine
records.

Acceptance evidence: the roadmap row and the registry row move from `ready` to
`closed` in the same commit as the closure record, and the amendment commit is
named in the records.

## 8. Failure, cancellation, restart, contention semantics

Not applicable in the runtime sense. The milestone edits records and adds a
tooling guard; it changes no concurrent state, no restart path, and no
recovery. The guard is bounded: it reads the nine records and the files they
cite.

## 9. Compatibility and migration

No migration, no configuration leaf, no stored state, no protocol, and no
runtime behaviour. A record's meaning is unchanged; only the accuracy of what
it says about itself changes.

## 10. Required tests

- Tooling — the new guard over the nine records, shown failing against a
  deliberately mislabelled citation and against a deliberately absolute path.
- Tooling — the existing governance guards, unchanged and passing:
  `tests/tooling/test_plan_status_consistency.py` and every other guard under
  `tests/tooling/`.
- Records — a read-through of each of the nine records confirming that its
  twelve sections, its single status line, its absence of a class line, and
  its vocabulary hold after the corrections.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Plus the narrowest focused target for the change:
`uv run pytest tests/tooling/ -q --tb=short -k plan_status_consistency`.

## 12. Documentation updates

- The nine closure records under `plans/closure/public-deployment/`.
- The public-deployment roadmap's milestone 45 body and its section 12 row.
- The registry's plan tables and a dated registration and closure paragraph.

## 13. Acceptance criteria

- Every citation in the nine records names a construct that is at the cited
  location, and every cited path is inside the repository.
- The two records tell one consistent account of what was executed, and no
  section contradicts another.
- Every result cell and every severity cell in the nine records uses a value
  `plans/closure/README.md` prescribes.
- Milestone 38's section 10 names the open cache-staleness finding and the
  milestone that owns it.
- The nine records keep their twelve sections, their single status line, their
  absent class line, and their `closed` dispositions.
- The new guard fails against both known-bad samples, and the full
  verification matrix passes.

## 14. Stop conditions

Stop and report rather than improvise when: a correction would need to change a
record's disposition rather than its facts; a record's execution account cannot
be established truthfully, in which case the record must say so rather than
assert either account; the citation sweep finds a defect in a record outside
this milestone's scope, which must be registered as its own corrective milestone
rather than repaired here; or the guard cannot distinguish a path inside the
repository from one outside it without a false positive over the nine records.

## 15. Closure evidence required

- The exact commands run and their results, including the full serial workspace
  suite, the strict Clippy matrix, and the tooling suite.
- The guard's output over all nine records, and the known-bad samples it is
  shown failing against.
- A before-and-after listing of every corrected citation, with the construct
  each one now names.
- The list of every out-of-repository citation removed and the in-repository
  evidence that replaced it.
- The second commit that names the amendment commit in the nine records.

## 16. Handoff notes

- This milestone edits records, not code. Do not let it drift into changing an
  implementation, a plan, a roadmap row, or a decision record.
- A closure record is a gate. Its value is that a later reader can check it;
  the four defect classes here are all failures of that check.
- The guard is the deliverable that matters. The corrections can be made by
  hand once; the guard is what keeps the next nine records honest.
- The untracked `artifacts/` tree and `mock.pid` are development artefacts and
  are never part of a change set, which is why the records may describe a
  capture but may not cite one.
