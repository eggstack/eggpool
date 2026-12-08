# Public Deployment Milestone 039 — Cost per session

Status: blocked

Repository baseline: `aeafcb06`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-39--cost-per-session`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; decision 2 forbids `cost_microdollars` in the public projection)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 7 keeps cost per session out until it has a store, a boundary, or an external supply)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (accepted; decision 5 selects no cost and groups by model alone — this milestone qualifies it)
- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` (accepted; the settlement record and the one-way reconciliation rule bound what cost may be shown and what it may never be used for)
- A new ADR (the next global number) is a hard dependency. It must decide whether cost may be published at all, what an inference session is, which cost is published (the operator's charged cost, the upstream cost, or a derived average), the currency and the unit, and the rounding and the suppression rule that keeps a small session's cost from being a pricing signal. Stop before implementation if the ADR is not accepted.
- The roadmap's deferred family may share one disclosure record: this plan states the decisions the disclosure family needs, and the first record accepted for that family is the one the sibling plans cite rather than opening a second one.

Primary class: capability

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` — the captured screenshots of `https://opencode.ai/data`. `ref_3.png` is the retention tail with session cost, token cost and cache ratio this milestone answers for the session dimension.
- `https://opencode.ai/data` — the live page the captures were taken from.

## 1. Objective

Publish what a session of use costs the instance: the cost a member's
conversation or working period incurred, beside the per-model and per-window
figures the page already publishes.

Two things are missing and neither is a formatting problem. The instance has
no notion of an inference session — the request log records requests, not the
conversation they belong to — and cost is a column the public projection is
forbidden to read.

## 2. Why this milestone is ready

Not ready at this baseline; the milestone is blocked on the disclosure ADR
named above. ADR-0024 decision 2 forbids the cost column, ADR-0017 decision 5
keeps the projection free of cost, and ADR-0029 decision 7 keeps the figure
out. A session definition is also an architecture decision, because the
instance has three plausible session boundaries and none of them is recorded
today.

The evidence below is why the plan is registered rather than handed off.

## 3. Current implementation evidence

- `rust/assets/db/migrations/0070_anchored_budget_windows.sql` — `user_budget_usage` is keyed by `(user_id, model_id, window, window_start)` and carries `cost_microdollars`, so the instance already keeps cost per member per model per window.
- `rust/assets/db/migrations/0059_user_budgets.sql` — the budget rule and usage tables, and the `user_budget_rule_audit` rows beside them.
- `rust/src/public_stats.rs` — the unit tests pin the forbidden-column list, which names `cost_microdollars`, `provider_cost_microdollars` and `local_cost_microdollars`.
- `rust/assets/db/migrations/0056_web_sessions.sql` — `web_sessions` is the console's browser sign-in session. It is not an inference session, and using it as one would publish the login's meaning as the request's meaning.
- `rust/assets/db/migrations/0057_request_attribution.sql` — `requests.user_id` binds member-attributed traffic, so a member's requests can be grouped, but nothing groups them into a session.
- `rust/src/db/repositories.rs` — the week and month projections group by model alone.
- `rust/src/public_site_content.rs` — the existing rate projection publishes a price without naming a provider, and marks an upper bound when providers disagree; it is the shape a published money figure takes here.

## 4. Invariants that must not regress

- Cost is published only as the ADR's decision allows; no account, credential, byte count, error text, request identity, or member reaches the page.
- A published cost never becomes a price, a quote, or a charge, and never enters a settlement, a tariff, or an admission decision.
- A published figure is never derived from a settlement record or an unreconciled balance.
- No figure is presented without the window it belongs to, and the page never sums across windows.
- The published model bound (25), the granularity (one day per bucket), the read budget, the cache, and the sixty-second cache lifetime are unchanged unless the ADR says otherwise.
- The surface stays unauthenticated, server-rendered and script-free, with its content security policy unchanged.
- The forbidden-column guard keeps every cost column out of every public query that the ADR does not name.
- No stored state, no configuration leaf, and no migration unless the ADR requires a session boundary to be recorded.

## 5. Scope

### In scope

- The inference-session definition the ADR chooses, and the boundary that
  carries it, if one is needed.
- The cost figure for a session over a published window, in the unit and
  currency the ADR decides.
- The projection that reads the cost the instance already keeps.
- The figure's label, its one-sentence definition, and the copy that states
  what a session is and what the cost covers.
- The suppression rule for a small session's cost, if the ADR requires one.

### Explicitly out of scope

- The settlement record, the tariff revision, the prepaid ledger, the
  allowance accounting, and the admission debit, which are the billing
  subsystem's own and are unchanged.
- Any per-member cost, any member's balance, and any per-account cost.
- The remaining deferred facts: unique users and weekly retention, market
  share by provider or by model author, geography, benchmark scores,
  per-model pages, the thirty-day percentile, and the caller-chosen period.
- The published models, their windows, and their figures.

## 6. Required production changes

**The session definition.** The ADR decides what an inference session is.
The candidate boundaries each cost something different: an idle timeout
between a member's requests, a member's day, a member's window, or a
client-supplied conversation id. The last is the most faithful to what a
reader means by a session and the most caller-controlled, so it is the one
the ADR must weigh. A boundary that has to be remembered needs a stored
session id or a derived grouping; a boundary that does not needs neither.

**The cost the instance keeps.** `user_budget_usage` keeps
`cost_microdollars` per member per model per window. If the ADR's session
is a window, the cost is already there. If it is shorter, the cost has to
be apportioned to it, and the apportionment rule is part of the ADR, because
a prorated figure is an estimate and must say so.

**The projection.** The new query reads the cost for the ADR's sessions over
the published window. It selects no account, no credential, no member
identity, and no error text. The forbidden-column guard is revised against
the ADR: the named cost column becomes allowed for this query and stays
forbidden everywhere else.

**The figure.** The figure is a panel beside the existing ones, with the
window's label, its own source statement, its own one-sentence definition,
and the copy that states what a session is, what the cost covers (the
operator's charged cost, the upstream cost, or an average), and that it is
not a price.

**The suppression rule.** A session cost small enough to reveal a single
member's spend is withheld or aggregated, as the ADR decides. A cost is a
money figure, and a money figure with a small denominator is a disclosure
about a person.

## 7. Ordered work packages

### Work package A — The disclosure ADR (hard dependency)

Intent: settle whether cost may be published, and what a session is.

Required changes: write and accept the ADR, qualifying ADR-0024 decision 2,
ADR-0017 decision 5, and ADR-0029 decision 7; record the rejected session
boundaries; decide the cost's meaning, its unit, and its suppression rule.

Acceptance evidence: an accepted ADR referenced from this plan and from the
roadmap.

### Work package B — The session boundary

Intent: give the figure a session, whether that needs storage or not.

Required changes: the session derivation the ADR chose; a stored session
boundary only if the ADR chose one, as one additive migration with a
checksum entry; the group-by that expresses it.

Acceptance evidence: a fixture proves two requests in one session group
together and requests in two sessions do not.

### Work package C — The projection

Intent: publish the cost for those sessions, from the cost the instance
already keeps.

Required changes: the cost query over the published window; the
apportionment rule if the ADR chose a shorter session; the suppression rule;
no account, credential, or member identity in the query.

Acceptance evidence: a unit test proves the published figure matches the
fixture's cost, that a suppressed session publishes the ADR's withheld state,
and that an apportionment is marked as an estimate.

### Work package D — The panel and the definition

Intent: publish the figure with its window, its unit, and its definition.

Required changes: the panel in the statistics renderer; the label; the
one-sentence definition in `render_stats_methodology`; the copy that states
what a session is and what the cost covers.

Acceptance evidence: the served markup carries the figure, its unit, its
definition, and the statement that it is not a price.

### Work package E — The guards and the documentation

Intent: keep the boundary and the money semantics visible.

Required changes: revise the forbidden-column guard against the ADR; state
the figure, its unit, and its session definition in the API reference; keep
the cost columns forbidden in every other public query.

Acceptance evidence: each guard passes against the implementation and is
shown failing against a deliberate violation.

## 8. Failure, cancellation, restart, contention semantics

The figure is a read. A failed read leaves the panel absent and the
failed-read degradation unchanged; the rest of the page keeps its figures.
A suppressed cost is a published decision and is rendered as such, not as an
error and not as zero.

The cost the projection reads is already durable: the budget usage rows are
written by the admission and settlement paths, so a restart does not lose or
double-count them. The public read path writes nothing.

## 9. Compatibility and migration

An instance upgrading publishes the cost figure under the ADR's rule; the
figures it already publishes are unchanged. If the ADR requires a stored
session boundary, that is one additive migration with a checksum entry; no
existing migration is edited, and an instance whose budget usage is empty
renders an empty figure rather than a zero that reads as a cost.

The crate is not published as a library API and the only consumer is this
repository, so a change to the published statistics types is not a public
compatibility event.

## 10. Required tests

- Unit — the session grouping; the apportionment, if there is one; the
  suppression rule at and below the threshold.
- Integration — `rust/tests/public_site_stats_leaderboard.rs` proves the
  figure is published with its window, its unit, and its definition.
- Negative — a fixture with a single session's cost below the threshold
  publishes the withheld state, not the cost.
- Guard — the forbidden-column guard fails a projection that selects an
  account, a credential, or an upstream cost column it does not name.
- Compatibility — the existing fixed-window targets pass unchanged, and the
  billing targets pass unchanged.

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

- `docs/api-reference.md` — the statistics section states the cost figure,
  its unit, its session definition, and that it is not a price.
- `CHANGELOG.md` under Changed — the statistics page publishes a cost per
  session, if the ADR admits one.
- The public-deployment roadmap's milestone 39 body and its status row.
- The registry's plan tables, its Public deployment row, and a paragraph
  recording the milestone's activation and closure.

## 13. Acceptance criteria

- The page publishes a cost per session for a published window, labelled with
  that window, its unit, and its definition.
- The page states what a session is and what the cost covers.
- A session's cost below the ADR's threshold is withheld, and the withheld
  state names the reason.
- No published figure is derived from a settlement record, and no published
  cost becomes a price, a quote, or a charge.
- No account, credential, byte count, error text, request identity, or
  member reaches the page.
- No stored state, no configuration leaf, and no migration unless the ADR
  required one.

## 14. Stop conditions

Stop and report rather than improvise when: the ADR is not accepted; the
session boundary can only be had from a caller-supplied conversation id that
the public surface would have to accept from an anonymous visitor; the cost
figure can only be produced by prorating a settlement record; or the work
would publish a member's own spend.

## 15. Closure evidence required

- The accepted ADR and the decisions it qualifies.
- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for the figure and for the withheld state,
  captured live against a rebuilt instance.
- The evidence that no settlement record feeds the figure and that the
  forbidden-column guard still holds.

## 16. Handoff notes

- The ADR is the gate, and it carries two decisions rather than one: cost
  may be published, and a session is defined.
- A cost figure on a public page is a price statement by accident. Say
  plainly what it is, what it covers, and that it is not a price.
- The sibling disclosure plans (M036 to M038, and M040 to M041) share this
  decision family; once one record is accepted, they cite it rather than
  opening another.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
