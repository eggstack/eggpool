# Public Deployment Milestone 045 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/045-the-nine-closure-records-and-their-evidence.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-45--the-nine-closure-records-and-their-evidence`

Repository baseline reviewed: `b1aad57b` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- The implementing commit is named in the follow-up commit that records it,
  because a commit cannot carry its own hash. The change set carries the nine
  corrected records, the tooling guard, this closure record, the roadmap rows,
  and the registry rows. The untracked `artifacts/` tree and `mock.pid` are
  development artefacts and are not part of the change set.

## 1. Executive finding

Milestone 045 is closed. The nine closure records of milestones 35 through 43
are now verifiable by a reader who has only the repository: every citation
resolves to the construct at the cited location, every cited path is inside
the repository, the two records that contradicted themselves about what ran
now tell one account, and every result and severity cell uses the template's
own vocabulary.

The nine dispositions stay `closed` and no closed scope is reopened. The
cache-staleness finding this review found is recorded against milestone 38,
with milestone 46 named as its owner; milestone 46's implementation has landed
and its closure record follows this one.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The three drifted citations name the construct the row claims | plans/closure/public-deployment/035-status.md:37; plans/closure/public-deployment/036-status.md:36; plans/closure/public-deployment/037-status.md:41 | pass | The refusal test, the member renderer, and the provider-share renderer are the constructs the rows name. |
| No record cites a path outside the repository | tests/tooling/test_closure_record_citations.py:267-279 | pass | Every `/tmp` path, every `artifacts/` capture, and every URL file citation is gone. |
| The two records tell one consistent account of what ran | plans/closure/public-deployment/035-status.md:48-109,125-140; plans/closure/public-deployment/036-status.md:48-111,127-142 | pass | Each record names the commands, their results, and which of them were first-hand in its closure session. |
| Every result cell and every severity cell uses a prescribed value | tests/tooling/test_closure_record_citations.py:290-302 | pass | The qualified result and the two placeholder severities were replaced by the template's own words. |
| Milestone 38's section 10 names the open cache-staleness finding and the milestone that owns it | plans/closure/public-deployment/038-status.md:101-114 | pass | The finding carries its severity, its impact, and milestone 46 as its corrective owner. |
| The nine records keep their twelve sections, their single status line, their absent class line, and their closed dispositions | tests/tooling/test_closure_record_citations.py:280-289 | pass | The guard reads the shape of every record it covers. |
| The new guard fails against a deliberately mislabelled citation and against a deliberately absolute path | tests/tooling/test_closure_record_citations.py:312-402 | pass | Both known-bad samples are shown failing, along with the other eight rules the guard carries. |
| An amended record states that it was amended, and a later commit names the amendment commit | plans/closure/public-deployment/035-status.md:42; plans/closure/public-deployment/043-status.md:34 | pass | Each amended section carries the amendment note, and the follow-up commit replaces the placeholder with the amendment commit. |

## 3. Production implementation evidence

The nine records under `plans/closure/public-deployment/` are corrected, and
the corrections are corrections of facts only.

The three drifted citations now name the constructs their rows claim: the
refused-period test in `rust/tests/public_site_stats_period.rs`, the member
renderer in `rust/src/server/public_site.rs`, and the provider-share renderer
in the same file. Every other citation in the nine records was re-verified
against the current files; a citation is a claim about a location, so a claim
that cannot be checked is not evidence.

The fifteen citations of paths outside the repository are replaced. Each record
that observed a rebuilt instance now says so plainly, names the date the
capture was taken, states that it was not retained because `artifacts/` is a
development artefact, and names the in-repository assertion that carries the
same claim: the Rust integration target, the tooling guard, or the served
markup assertion.

The two records that contradicted themselves about what ran now tell one
account each. Sections 4, 7, and 9 of `035-status.md` and of
`036-status.md` agree, and each account distinguishes the commands that were
first-hand in that closure session from the ones inherited from the shared
evidence brief.

The vocabulary cells now carry the template's own words: a result cell carries
`pass`, `fail`, `partial`, or `not run`, and a severity cell carries
`critical`, `high`, `medium`, or `low`. A record with no outstanding
finding says so in the section's prose and uses the severity of the finding it
actually closes.

The guard `tests/tooling/test_closure_record_citations.py` extracts every
`path:line` and `path:line-line` citation from the public deployment closure
records, asserts that each resolves inside the cited file, asserts that no
cited path leaves the repository, asserts the template's shape and
vocabularies, and is shown failing against a deliberately mislabelled
citation, a deliberately absolute path, an `artifacts/` capture, a URL file
citation, a home-relative path, a duplicate status line, a missing numbered
section, a class line, and an out-of-vocabulary result and severity.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

### Results

Executed in this session: formatting, default and no-default strict Clippy, the no-default-features check, Ruff format and check, Pyright, and the release-document validation all passed. The serial Rust workspace suite passed 1,785 tests with 0 failures and 2 ignored across 117 test binaries; the tooling suite reported 459 passed and 1 skipped.

The guard passed over every record it covers, and each of its known-bad
samples was shown failing. A separate sweep resolved every `path:line`
citation in the nine records against the current tree and confirmed that every
cited line still holds content that existed before this change set, so no
citation points at a line that the change set moved.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| A closure record stays immutable except for factual corrections, and no disposition, requirement row, invariant review, or roadmap disposition changes | The nine records keep their `closed` dispositions and their twelve sections; tests/tooling/test_closure_record_citations.py:280-289 |
| The nine records keep their twelve sections in order, exactly one `Status:` line, and no `Class:` line | tests/tooling/test_closure_record_citations.py:280-289 |
| Every correction is a correction of a fact | The corrections are a citation, an execution account, a cell's word, and a finding's owner |
| No accepted ADR is rewritten and no plan's status changes | The change set touches no decision record and no plan outside this milestone's own |
| The registry's rows for the nine milestones keep naming the implementation commits `6371f876` and, for milestone 43, `22ba1a4c` | plans/registry.md |
| No closure record cites a path outside the repository after this milestone | tests/tooling/test_closure_record_citations.py:267-279 |

## 6. Failure and recovery review

Not applicable in the runtime sense. The milestone edits records and adds a
tooling guard; it changes no concurrent state, no restart path, and no
recovery. The guard is bounded: it reads the closure records and the files
they cite.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, no protocol, and no
runtime behaviour. A record's meaning is unchanged; only the accuracy of what
it says about itself changes.

## 8. Security review

The records carry no credential, prompt, raw request body, or cache key, and
the correction introduces none. The guard reads tracked files only, holds no
secret, and makes no network call.

## 9. Documentation and operations

The guard is the deliverable that matters: the corrections can be made by hand
once, and the guard is what keeps the next records honest. The nine records
each state that they were amended, in the section the correction touches, so
a later reader can tell an original statement from a corrected one. Because a
record cannot name the commit that amends it, the amendment is followed by a
second commit that names it, exactly as the repository did for milestone 34's
implementation commit.

## 10. Unresolved findings

One finding remains open and is owned by milestone 46.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | At the M038 review baseline, `[public_stats].model_authors` was classified `Live`, while the period cache's entry carried only the period and database identity, so a live correction kept publishing the previous attribution for up to sixty seconds. | The operator's corrected attribution reached the page only at the next cache expiry, and the record did not disclose it. | Owned by milestone 46, `plans/implementation/public-deployment/046-the-author-map-and-the-period-cache-identity.md`. Its implementation has landed; the finding is closed by that milestone's closure record. |

## 11. Roadmap disposition

Milestone 045 closes. Each of the nine records can be followed to the code,
the test, and the evidence it claims, and the guard keeps the next record
honest. The nine dispositions stay `closed` and no closed scope is reopened.
Roadmap row 45 reads `closed`, and the implementation plan status is
`implemented`.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; its row in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M045; the most-recently-closed summary line, which now
  names this milestone; and a dated registration paragraph for this milestone.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 45's row in the
  milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/045-the-nine-closure-records-and-their-evidence.md`:
  the plan, whose status is `implemented`.
