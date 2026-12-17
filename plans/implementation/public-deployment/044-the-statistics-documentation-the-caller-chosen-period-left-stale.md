# Public deployment Milestone 044 — The statistics documentation the caller-chosen period left stale

Status: implemented

Repository baseline: `274193fd`

Corrective pass over:

- `plans/implementation/public-deployment/035-a-caller-chosen-statistics-window.md`
- `plans/closure/public-deployment/035-status.md`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-44--the-statistics-documentation-the-caller-chosen-period-left-stale`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0031-a-caller-chosen-statistics-window.md` (accepted; it decides the closed period vocabulary, the caller-chosen window, the store each span reads, and the read budget the documentation must describe)
- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` (accepted; decisions 1 to 7 decide the figures the documentation must describe, and decision 3's window list is qualified by ADR-0035)
- `plans/adrs/ADR-0035-the-provider-share-window-and-the-open-ended-quantile.md` (accepted; it qualifies ADR-0032 decision 3, so the provider share follows the selected aggregate-backed period)

Primary class: polish

## 1. Objective

Make the two documents that describe the public statistics page describe the page
as it now is, so an operator reading either one is not told that the feature
M035–M043 shipped does not exist.

1. `docs/deployment.md` still describes a three-fixed-window page whose window no
   visitor may move, that selects no provider and no geography, and whose
   thirty-day view carries no percentile. Every one of those statements was true
   before M035 and is false now.
2. `AGENTS.md` still instructs that "Neither window may become caller-controlled:
   no query parameter changes a window", which is the exact opposite of what
   M035 implemented and what ADR-0031 accepted.

No published figure, query, route, store, configuration leaf, or rendering
changes. This milestone edits prose and adds the guard that keeps it true.

## 2. Why this milestone is ready

M035–M043 are closed, ADR-0031 and ADR-0032 are accepted, and ADR-0035 is
accepted. The page's behaviour is settled; only its description is stale. No
decision is outstanding and no dependency is unmet.

## 3. Current implementation evidence

- `docs/deployment.md:280` — "Public stats publish three fixed windows and use a
  short-lived process-local cache."
- `docs/deployment.md:282-293` — the three fixed windows, including at
  `:287-289` "Last 30 days … It carries no percentile, because the aggregate store
  keeps a sum rather than a distribution."
- `docs/deployment.md:294-296` — "Neither projection selects a provider, an
  account, a cost column, a request identity, or a geography, and no window is
  caller-controlled. A native control chooses which of the three windows is on
  screen; it carries no parameter, so no request can move a window's span."
- `docs/deployment.md:298-300` — the freshness line that states "visitors cannot
  change the fixed window".
- `AGENTS.md:168-177` — "The public statistics page publishes two fixed windows
  from two stores … Neither window may become caller-controlled: no query
  parameter changes a window, a granularity, or a series bound." The same
  bullet carries the cache-read-share rule, which remains correct.
- `docs/api-reference.md:229-241` — the accurate description this milestone
  brings the other two documents into line with: the period grammar, the eight
  admitted tokens, the 400 refusal, and "The period is the only caller-controlled
  input".
- `CHANGELOG.md:384-395` — the accurate changelog entry for the same change.
- `rust/src/public_stats.rs:69` — `PUBLIC_PERIODS`, the closed eight-token
  vocabulary the documentation must name.
- `rust/src/server/public_site.rs:2311-2340` — the native GET period control.
- `rust/src/db/repositories.rs:2711-2735` and `rust/src/server/public_site.rs:2549-2575`
  — the provider share, published for the aggregate-backed periods only.
- `rust/src/db/repositories.rs:2737-2748` and `rust/src/server/public_site.rs:2577-2600`
  — the country-level geography, published for the request-backed periods only.
- `rust/src/public_latency.rs` and `rust/src/server/public_site.rs:2470-2496` —
  the estimated thirty-day percentile, its resolution, and its lower-bound note.

## 4. Invariants that must not regress

- No canonical long-term document is edited: `plans/000-long-term-specification.md`,
  `plans/001-terminology-and-domain-model.md`, and `plans/002-long-term-roadmap.md`
  stay as they are.
- No published figure, threshold, store, read budget, cache, route, query
  parameter, disclosure boundary, or rendering changes. This milestone changes
  prose only.
- The documentation continues to name the disclosure boundary, the one-percent
  provider rule, the five-request geography minimum, the five-member minimum,
  the refusal of cost per session, the single-origin rule, and the script-free
  surface. Correcting the window list is not a licence to drop a rule.
- `AGENTS.md` keeps its role as an index of the conventions agents miss, and does
  not grow deep-dive detail or a copy of the API reference.
- The cache-read-share rule keeps its single definition and its existing wording
  in both documents.
- The two documents do not contradict each other or `docs/api-reference.md` after
  the change.

## 5. Scope

### In scope

- The public-statistics section of `docs/deployment.md`.
- The public-statistics bullet in `AGENTS.md`.
- A tooling guard that fails when either document describes a window list, a
  provider share, a geography, or a percentile that the shipped page does not
  have, or when either document says the window may not be chosen.
- The registry and roadmap entries this milestone's registration needs.

### Explicitly out of scope

- The API reference and the changelog, which already describe the page
  correctly. They are read here as the source of truth, not edited.
- Any other `docs/` page, any `architecture/` deep dive, and the release-doc
  validator's existing rules.
- The public surface, its markup, its stylesheet, and its content security
  policy.
- The other two corrective milestones this review registered: the closure
  records' evidence, and the author map's cache identity.

## 6. Required production changes

**`docs/deployment.md`.** The three-fixed-window description becomes a
description of the eight caller-chosen periods: the closed vocabulary, the
`?period=` parameter as the one caller-controlled input on the page, the
`7d` default, the 400 refusal of an empty, malformed, unknown, or unlisted
token, the store each span reads, and the hourly or daily granularity each span
uses. The paragraph that says no projection selects a provider or a geography
becomes the two-panel statement that ADR-0035 and ADR-0032 decide: the provider
share follows the selected aggregate-backed period, the geography follows the
selected request-backed period, and the thirty-day view publishes an estimated
time-to-first-token percentile whose open-band figure is a lower bound. The
freshness line stops saying that visitors cannot change the window and says
what the page actually does.

**`AGENTS.md`.** The bullet stops forbidding what ADR-0031 decided. It states
the closed period vocabulary, that the period is the only caller-controlled
input on the page, that a span of at most twenty-four hours is answered from the
request log while a longer span is answered from the aggregate store, and that
the aggregate store's sum still cannot produce the request-backed day's exact
percentiles. The prohibition it carries today is narrowed to what remains true:
no query parameter changes a granularity, a series bound, a threshold, or a
figure beyond the period.

**The guard.** A tooling guard reads both files and fails when either describes
a fixed three-window or two-window page, when either says the window may not be
chosen, when either omits the provider share, the geography, or the estimated
percentile, or when either names a period token outside the closed vocabulary.
The guard must fail against a deliberate violation, exactly as the other public
surface guards do.

## 7. Ordered work packages

### Work package A — The deployment guide's statistics section

Intent: make the operator-facing guide describe the shipped page.

Required changes: rewrite `docs/deployment.md:280-300` against the period
vocabulary, the two stores, the two disclosure panels, the estimated percentile,
and the one caller-controlled input. Keep the section's existing voice, its
enumeration style, and every disclosure rule it already carries.

Acceptance evidence: the section names all eight periods, the provider share,
the geography, and the estimated percentile; it states that the period is
chosen by the visitor through a native control; and it contradicts neither
`docs/api-reference.md` nor the served page.

### Work package B — The agent instruction file

Intent: stop the repository's own instructions from forbidding a shipped
feature.

Required changes: correct `AGENTS.md:168-177` in place. Keep the bullet's
existing structure and its cache-read-share sentence. Do not add a second
statistics bullet, and do not copy the API reference's prose.

Acceptance evidence: the bullet no longer says the window may not be
caller-controlled, it names the period vocabulary, and it still carries the
week-versus-day store rule and the cache-read-share rule.

### Work package C — The guard

Intent: keep both documents from drifting back.

Required changes: one tooling guard over the two files, in
`tests/tooling/`, asserting the statements above. Show it failing against a
deliberate violation of each rule it carries.

Acceptance evidence: the guard passes against the corrected documents and fails
against a known-bad sample of each kind.

### Work package D — The registration

Intent: keep the roadmap and the registry truthful.

Required changes: this plan's registration is already recorded. The closure
record's section 12 names the registry rows this milestone's completion updates.

Acceptance evidence: the roadmap row and the registry row move from `ready` to
`closed` in the same commit as the closure record.

## 8. Failure, cancellation, restart, contention semantics

Not applicable in the runtime sense. The milestone edits prose and adds a
tooling guard; it changes no concurrent state, no restart path, and no
recovery. The guard reads repository files at test time and is bounded by the
files' sizes.

## 9. Compatibility and migration

No migration, no configuration leaf, no stored state, no protocol, and no
runtime behaviour. An operator who follows `docs/deployment.md` after this
milestone is told what the running instance does.

## 10. Required tests

- Tooling — the new guard over `docs/deployment.md` and `AGENTS.md`, shown
  failing against a deliberate violation of each rule it carries.
- Tooling — the existing documentation and release-doc guards, unchanged and
  passing: `tests/tooling/test_public_stats_periods.py`,
  `tests/tooling/test_public_stats_disclosure_family.py`, and
  `scripts/validate_release_docs.py`.
- Documentation — a read-through that the two documents, the API reference, and
  the changelog agree on the period vocabulary, the two stores, the provider
  share, the geography, and the estimated percentile.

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
`uv run pytest tests/tooling/ -q --tb=short -k public_stats`.

## 12. Documentation updates

- `docs/deployment.md` — the public-statistics section.
- `AGENTS.md` — the public-statistics bullet.
- The public-deployment roadmap's milestone 44 body and its section 12 row.
- The registry's plan tables and a dated registration and closure paragraph.

## 13. Acceptance criteria

- `docs/deployment.md` names all eight admitted periods, says the period is
  chosen by the visitor, names the provider share, the geography, and the
  estimated thirty-day percentile, and states no window may be moved by any
  other input.
- `AGENTS.md` does not forbid the caller-chosen period, names the closed
  period vocabulary, and keeps the week-versus-day store rule and the
  cache-read-share rule.
- Neither document contradicts `docs/api-reference.md` or the served page.
- The new guard fails against a deliberate violation of each rule it carries.
- The full verification matrix passes and no published figure, route, query, or
  stored state changed.

## 14. Stop conditions

Stop and report rather than improvise when: a correction would require editing
a canonical long-term document; the two documents cannot be reconciled without
changing a published figure or a disclosure rule; the guard cannot be written
without freezing a period vocabulary the accepted records do not fix; or the
work would extend into the API reference or the changelog, which are already
correct and belong to the shipped change set rather than to this milestone.

## 15. Closure evidence required

- The exact commands run and their results, including the full serial workspace
  suite, the strict Clippy matrix, and the tooling suite.
- The new guard's output, and the known-bad sample it is shown failing against.
- A before-and-after read of both documents' statistics sections.
- The statement that no published figure, route, query parameter, stored state,
  or configuration leaf changed, with the diff as evidence.

## 16. Handoff notes

- This is a prose milestone. It is the cheapest of the three corrective
  milestones and the one with the widest blast radius on how the repository
  reads, because `AGENTS.md` is what every later agent obeys.
- Do not "fix" the documents by deleting a rule you cannot restate. Every
  disclosure rule the current text carries is still in force.
- The API reference and the changelog are the model to follow: they already
  describe the shipped behaviour, and this milestone brings the other two
  documents into line with them rather than inventing a third account.
- The untracked `artifacts/` tree and `mock.pid` are development artefacts and
  are never part of a change set.
