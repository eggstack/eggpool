# Public Deployment Milestone 036 — Unique users and weekly retention

Status: blocked

Repository baseline: `aeafcb06`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-36--unique-users-and-weekly-retention`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 7 keeps unique users and weekly retention out until each has a store, a boundary, or an external supply)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (accepted; decision 5 groups by model alone and selects no request identity, and decision 6 keeps the window not caller-controlled — this milestone qualifies both)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; decision 2 forbids a member dimension in the week projection, and decision 8 forbids a query parameter that changes a window)
- A new ADR (the next global number) is a hard dependency. It must decide whether a member-derived count may be published at all, the minimum denominator below which no count is published, the definition and the cohort of a retention figure, the aggregate that carries the member key, and the retention window. Stop before implementation if the ADR is not accepted.
- The roadmap's deferred family may share one disclosure record: this plan states the decisions the disclosure family needs, and the first record accepted for that family is the one the sibling plans cite rather than opening a second one.

Primary class: capability

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` — the captured screenshots of `https://opencode.ai/data`. `ref_2.png` is the new-models, unique-users and weekly-retention sections this milestone answers.
- `https://opencode.ai/data` — the live page the captures were taken from.

## 1. Objective

Publish two member-derived figures a reader asks of a busy instance: how many
distinct members used it in the window, and what share of the members who
started in one week came back in a later one.

Both figures are about people, not about models. That is the whole of the
difficulty: a count of distinct members is a count of identifiable people,
and on a small instance a count of two is a naming of two.

## 2. Why this milestone is ready

Not ready at this baseline; the milestone is blocked on the disclosure ADR
named above, because publishing a member-derived count moves the disclosure
boundary that ADR-0017 set and ADR-0029 decision 7 kept closed.

The stores are not the obstacle. The request log already carries a member
dimension: `rust/src/db/hot_statements.rs` binds `requests.user_id` for
member-attributed traffic, and migration `0057_request_attribution.sql`
added the column with its index. The aggregate store is the obstacle: it has
no member key at all.

## 3. Current implementation evidence

- `rust/src/db/hot_statements.rs` — the hot request insert binds `user_id`, `credential_id`, `auth_epoch`, `principal_kind`, `request_kind` and `parent_proxy_request_id`, so a member-attributed request carries its member.
- `rust/src/coordinator/publication.rs` — falls back to `legacy_shared_key()` for traffic that is not member-attributed, so `requests.user_id` is NULL for shared-key traffic; a distinct-member count must say so rather than count NULL as a member.
- `rust/assets/db/migrations/0057_request_attribution.sql` — adds `requests.user_id` and indexes `(user_id, started_at DESC, id DESC)`.
- `rust/assets/db/migrations/0032_usage_rollups.sql` — the aggregate store's primary key is `(bucket_start, bucket_size_s, provider_id, model_id, account_id, protocol, streamed, status)`; it carries sums and counts, and it carries no member.
- `rust/assets/db/migrations/0055_user_identity.sql` — `users.created_at` records the signup cohort a retention figure needs.
- `rust/src/public_stats.rs` — the public projection; its unit tests pin the forbidden-column list, which today names no member column.
- `rust/src/db/repositories.rs` — the week and month projections group by model alone and select no member dimension.

## 4. Invariants that must not regress

- No figure is presented without the window it belongs to, and the page never sums across windows.
- The disclosure boundary is unchanged until the ADR moves it, and no account, credential, request identity, or cost reaches the page.
- A member is never identified: no member id, no email, no credential, and no per-member row is published.
- A count below the ADR's minimum denominator is not published as a count; the page states that it was withheld and why.
- The published model bound (25), the granularity (one day per bucket), the read budget, the cache, and the sixty-second cache lifetime are unchanged unless the ADR says otherwise.
- The surface stays unauthenticated, server-rendered and script-free, with its content security policy unchanged.
- A member-derived count never becomes a routing or admission input.
- No stored state, no configuration leaf, and no migration unless the ADR requires the member-keyed aggregate.

## 5. Scope

### In scope

- The distinct-member count for a published window, and the retention figure
  with its cohort and its retention window.
- The aggregate that carries the member key, if the ADR requires one.
- The minimum-denominator rule that withholds a small count, and the copy
  that says a count was withheld.
- The definition of each new figure in the methodology block, in one
  sentence each, as ADR-0029 decision 4 requires.
- The documentation that states the denominator rule.

### Explicitly out of scope

- Per-member rows, member identity, and any figure that identifies a member.
- The remaining deferred facts: market share by provider or by model author,
  cost per session, geography, benchmark scores, per-model pages, the
  thirty-day percentile, and the caller-chosen period.
- The admission, routing, and budget paths, which read the member dimension
  for their own purposes and are unchanged.
- The published models, their windows, and their figures.

## 6. Required production changes

**The member-keyed aggregate.** The week and the month are read from the
aggregate store, which has no member key. Publishing a distinct-member count
over a rollup-backed window therefore needs either a member-keyed aggregate
(or a bounded request scan, which ADR-0024's decision drivers rejected for the
day's percentile for the same reason) or the ADR's decision to publish the
count over the request-backed day only. This is the ADR's decision, not the
implementer's.

**The count.** A distinct-member count is `COUNT(DISTINCT user_id)` over
the window, excluding the NULL that shared-key traffic carries. The
exclusion is stated on the page, because a reader who compares the count with
the request count must know that some traffic has no member.

**The denominator rule.** Below the ADR's minimum denominator, the figure is
withheld rather than published, and the page says the count was withheld
because the window's traffic was too small to publish a number about people
without identifying them. This is the difference between a figure and a
naming.

**Retention.** A retention figure needs a cohort, a cohort anchor, and a
later window. `users.created_at` is the cohort anchor the store already
keeps. The ADR decides the cohort's definition (all members who signed up
in a window, or the members active in a window), the retention window, and
the measure (a member counts as retained when it made a request in the later
window).

**The projection.** The new queries group by model where the figure is a
model figure and by member cohort where the figure is a cohort figure. They
select no account, no credential, no cost, and no member identity, and the
forbidden-column guard gains the member columns the queries must never
select.

**Documentation and guards.** The methodology block gains one sentence per
new figure, as ADR-0029 decision 4 and the one-sentence rule M034 pinned
require. The tooling guard that forbids a member column in the public SQL is
revised against the ADR rather than deleted.

## 7. Ordered work packages

### Work package A — The disclosure ADR (hard dependency)

Intent: settle the minimum denominator, the cohort, the retention window, and
the measure before any code exists.

Required changes: write and accept the ADR, qualifying ADR-0029 decision 7,
ADR-0017 decisions 5 and 6, and ADR-0024 decisions 2 and 8; record the
rejected options, including the one that publishes every count as it is.

Acceptance evidence: an accepted ADR referenced from this plan and from the
roadmap.

### Work package B — The member-keyed aggregate, if the ADR requires one

Intent: answer a distinct-member count over a rollup-backed window without a
raw scan of the request log.

Required changes: one append-only migration with a checksum entry; a
member-keyed aggregate that carries a distinct-member count per bucket; the
flush path that maintains it, on the same schedule the existing aggregate
uses.

Acceptance evidence: a fixture proves the aggregate's distinct-member count
equals the request log's over the same span, including the NULL exclusion.

### Work package C — The count and the denominator rule

Intent: publish a count about people, or say plainly that it was withheld.

Required changes: the distinct-member count over the ADR's windows; the
minimum-denominator rule and its typed withholding; the copy that states the
exclusion of shared-key traffic.

Acceptance evidence: an integration target proves the count is published
above the denominator, withheld below it, and that the withheld state names
the reason.

### Work package D — Retention

Intent: publish a retention figure with a stated cohort and a stated window.

Required changes: the cohort query over `users.created_at`; the later-window
activity measure; the definition of a retained member; the figure and its
one-sentence definition.

Acceptance evidence: an integration target proves the figure for a fixture
with a known cohort and a known return rate.

### Work package E — The guards and the documentation

Intent: keep the boundary and the copy visible to the next agent.

Required changes: extend the forbidden-column guard with the member columns;
add the two new figures to the methodology block in one sentence each; state
the denominator rule in the API reference.

Acceptance evidence: each guard passes against the implementation and is
shown failing against a deliberate violation.

## 8. Failure, cancellation, restart, contention semantics

Both figures are reads. A failed read leaves the affected figure absent and
the failed-read degradation unchanged; the rest of the page keeps its
figures. A withheld count is not a failure — it is a published decision, and
it is rendered as such.

The aggregate's flush is the existing flush: bounded, periodic, and
idempotent per bucket, so a restart re-flushes a bucket rather than
double-counting it. The distinct-member count is not additive across
buckets — it is a distinct count per bucket — so the window's count is a
distinct count over the buckets, never a sum of bucket counts.

Nothing is written by the public read path, so there is no partial state to
reconcile.

## 9. Compatibility and migration

An instance upgrading publishes the new figures only under the ADR's rule,
and the figures it already publishes are unchanged. If the ADR requires the
member-keyed aggregate, that is one append-only migration; no existing
migration is edited, and an instance whose aggregate is empty renders the
withheld state rather than a zero that reads as a count.

The crate is not published as a library API and the only consumer is this
repository, so a change to the published statistics types is not a public
compatibility event.

## 10. Required tests

- Unit — the distinct-member count excludes the shared-key NULL; the
  denominator rule withholds below the threshold and publishes at and above
  it; the retention measure counts a member once.
- Integration — `rust/tests/public_site_stats_leaderboard.rs` proves the two
  figures are published, labelled with their window, and withheld below the
  denominator.
- Negative — a fixture whose traffic is entirely shared-key publishes the
  excluded state, not a count of one.
- Guard — the forbidden-column guard fails a projection that selects a member
  column, and the methodology guard fails a definition of more than one
  sentence.
- Compatibility — the existing fixed-window targets pass unchanged.

All Rust targets run serial (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Plus the narrowest focused target for the change:
`cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1`.

## 12. Documentation updates

- `docs/api-reference.md` — the statistics section states the two figures,
  the denominator rule, and the shared-key exclusion.
- `CHANGELOG.md` under Changed — the statistics page publishes a distinct
  member count and a retention figure, if the ADR admits them.
- The public-deployment roadmap's milestone 36 body and its status row.
- The registry's plan tables, its Public deployment row, and a paragraph
  recording the milestone's activation and closure.

## 13. Acceptance criteria

- The page publishes a distinct-member count and a retention figure, each
  labelled with the window it belongs to and defined in one sentence.
- A window whose traffic is below the ADR's minimum denominator publishes no
  count and states that it was withheld.
- No member is identified: no member id, no email, no credential, and no
  per-member row reaches the page.
- Shared-key traffic is excluded from the count and the exclusion is stated.
- The published models, their windows, their figures, the read budget, the
  cache, and the script-free surface are unchanged.
- No stored state, no configuration leaf, and no migration unless the ADR
  required one.

## 14. Stop conditions

Stop and report rather than improvise when: the ADR is not accepted; the
count can only be produced by scanning the request log over an arbitrary
span; the minimum denominator cannot be expressed as a rule the renderer can
apply without a per-window store; the retention cohort cannot be derived from
`users.created_at` and the request log without identifying a member; or the
work would publish a member dimension outside the public statistics page.

## 15. Closure evidence required

- The accepted ADR and the decisions it qualifies.
- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for both figures and for the withheld state,
  captured live against a rebuilt instance.
- The evidence that no member is identified on the page.
- The evidence that the forbidden-column guard and the one-sentence
  methodology guard pass against the implementation.

## 16. Handoff notes

- The ADR is the gate. The hardest question in it is not the store, which
  has the member dimension where it is needed, but the denominator: what
  count of people is too small to publish.
- A withheld figure and an absent figure are different states. Do not
  render a withheld count as zero, and do not render it as an error.
- The sibling disclosure plans (M037 to M041) share this decision family;
  once one record is accepted, they cite it rather than opening another.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
