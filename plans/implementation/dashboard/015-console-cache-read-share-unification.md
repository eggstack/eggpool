# Dashboard Milestone 015 — One console cache-read share

Status: implemented

Repository baseline: `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`

Source roadmap:

- `plans/subsystems/dashboard-roadmap.md#7-milestones`

Long-term requirements:

- `plans/000-long-term-specification.md` — §2 end-state invariants (one
  canonical derivation read by every consumer; an operator-facing figure means
  the same thing everywhere it appears)
- `plans/001-terminology-and-domain-model.md` — normative language for
  canonical usage, cache read, cache write, and the published share
- `plans/002-long-term-roadmap.md` — sustaining work must preserve public
  compatibility

Applicable ADRs:

- `plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md` (accepted
  2026-12-11). Decision 3 already requires that the console cache telemetry
  read the same derivation and that the console and public aggregate token
  totals stop adding a cache counter to an input count that may already
  contain it; decision 3 also states that the published share is never called
  a hit rate. This milestone brings the console into line with that decision;
  it does not reopen, supersede, or amend the record.

Primary class: invariant

## 1. Objective

One bounded outcome: every console surface that publishes a cache-read share
publishes the same canonical share, derived once in the wire kernel, and the
console no longer calls that share a hit rate.

Concretely, the overview summary card, the per-account table, the per-model
table, and the cache observability page read one share. The denominator is
the canonical prompt size, the uncached input plus the cache read. No console
surface derives the share on its own.

## 2. Why this milestone is ready

No hard dependency is open. ADR-0037 is accepted and decides the convention
and the denominator. The originating milestone is
`plans/implementation/request-admission-wire/011-canonical-usage-cache-accounting.md`
with its closure record `plans/closure/request-admission-wire/011-status.md`,
whose disposition moved to `corrective pass required` after the audit at
baseline `b407ea6c`. The console surfaces are owned by this subsystem, so the
correction lands here; the wire-kernel boundary cases belong to the
request-admission-wire corrective milestone
`plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md`
and the operator re-pricing boundary belongs to the operations-cli corrective
milestone.

## 3. Current implementation evidence

**The console publishes a second, different share.** The canonical share is
the cache read over the canonical prompt size, the uncached input plus the
cache read
(`rust/crates/eggpool-wire/src/ir.rs:926`-`:936`,
`cache_read_share_pct_for_counts`), and the public projection reads it
(`rust/src/public_stats.rs:793`-`:798`). The dashboard's own summary
projection reads the same helper
(`rust/src/db/repositories.rs:1019`-`:1022`). The overview page does not: it
derives its own ratio in Rust with a denominator that also counts the cache
write (`rust/src/server/dashboard/render/overview.rs:647`-`:656`), and the
per-account and per-model tables derive theirs in SQL with the same
denominator (`rust/src/db/repositories.rs:1085`,
`rust/src/db/repositories.rs:1154`). The two numbers agree only when no
cache write was recorded in the window: a fully cached prompt with a cache
write publishes 100.0% canonically and a smaller figure in the console.

**The console calls the share a hit rate.** The overview card is titled
"Provider cache hit rate" and its subtext reads "cache reads / total input"
(`rust/src/server/dashboard/render/overview.rs:464`-`:468`), and the cache
page's own metric list still carries the row label "Provider cache hit rate"
with the value "not collected"
(`rust/src/server/dashboard/render/cache.rs:100`). ADR-0037 decision 3
states that the published share is never called a hit rate. The tooltip above
the overview card admits the disagreement in prose: it tells the operator that
the cache page reports a different rate
(`rust/src/server/dashboard/render/overview.rs:29`-`:31`).

**The denominator is re-derived inline in three places.** The overview page
computes the accounted token total with an inline expression
(`rust/src/server/dashboard/render/overview.rs:102`-`:103`), the overview
share with a second inline expression
(`rust/src/server/dashboard/render/overview.rs:649`-`:652`), and the
per-account and per-model rows in SQL
(`rust/src/db/repositories.rs:1085`,
`rust/src/db/repositories.rs:1154`). The ratio columns are read as raw SQL
values (`rust/src/db/repositories.rs:1125`,
`rust/src/db/repositories.rs:1190`) and printed by the table renderers
(`rust/src/server/dashboard/render/accounts.rs:165`,
`rust/src/server/dashboard/render/models.rs:193`).

**A stale comment states the old convention.** The public weekly model
projection carries a comment that a model's tokens are its input plus its
output and that the cache counters stay beside them because a provider's
input count may already contain the reads it served from cache
(`rust/src/db/repositories.rs:3150`-`:3155`). Under the accepted convention
a post-change row's input count does not contain the cache read, so the
comment describes the pre-change row shape while sitting next to the
canonical projection.

**The cache page already reads the canonical share.** The cache
observability panel reads `cache_read_share_pct` from the dashboard JSON
projection (`rust/src/server/dashboard/render/cache.rs:20`-`:24`), which is
the canonical helper applied to the canonical prompt size
(`rust/src/db/repositories.rs:1015`-`:1022`). This page is the reference
behavior the other surfaces must match.

**Why the original verification did not find this.** The console evidence the
originating milestone carried asserted the shared projection on the dashboard
JSON path: the focused regression checks the cache read share and the
eligible-input count on the observability projection
(`rust/tests/dashboard_filters.rs:98`-`:128`). It never rendered the
overview card, the per-account table, or the per-model table, and it never
compared the three surfaces against each other. The deliberate-revert
demonstration reverted the canonical derivation, which changes every counter
at once, so the three derived ratios moved together and their disagreement
never appeared. No assertion anywhere read the card's title, so the hit-rate
label was never checked.

## 4. Invariants that must not regress

- The dashboard remains observational: it projects runtime facts and never
  becomes a second accounting authority.
- One derivation: the console share is read from the canonical helper, never
  re-derived in Rust or in SQL.
- The cache write is not part of the prompt size. Adding a cache write to the
  denominator changes the published number and is not permitted without an
  ADR.
- The published figure is not called a hit rate anywhere in the console.
- The tooltip beside every console number describes the rule that number
  follows, and it names the same rule the other surfaces use.
- No credential, prompt, raw body, cache key, or other secret-bearing content
  enters a dashboard query, rendered page, JSON endpoint, or closure
  evidence.
- Dynamic HTML stays escaped and the dashboard JSON stays safe against
  markup or script termination.
- The embedded frontend assets stay byte-stable: this milestone changes
  server-rendered text and SQL, not the shipped CSS, JavaScript, or Chart.js.
- No new dependency, configuration leaf, schema migration, or public status
  code is added by this milestone.

## 5. Scope

### In scope

- The overview summary card that carries the cache-read share.
- The overview page's tooltip text for that card.
- The per-account and per-model table columns that carry a cache-read ratio.
- The cache page's stale metric row label.
- The inline denominators and the stale convention comment in the dashboard
  query module.

### Explicitly out of scope

- The Anthropic streaming validation and the total-token rule: corrected by
  `plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md`.
- The operator cost re-pricing convention boundary: corrected by the
  operations-cli corrective milestone.
- The milestone-identifier and closure-claim governance defects: corrected by
  the planning-governance corrective milestone.
- The public site's published share, its methodology sentence, and the
  pre-change row boundary ADR-0037 decision 5 states. Those are unchanged
  here; the console must agree with them, not the other way round.
- Any change to the quota fold, settlement arithmetic, the tariff, or a
  price.
- Any change to the shipped frontend assets.

## 6. Required production changes

- `rust/src/server/dashboard/render/overview.rs`: the overview card reads
  the canonical share from the canonical helper, with the canonical prompt
  size as the denominator, and the card title and subtext name the share
  rather than a hit rate. The inline denominator expressions are replaced by
  a shared local helper or by the canonical projection, not duplicated.
- `rust/src/server/dashboard/render/overview.rs`: the tooltip beside the
  card states the rule the number follows, in the same words the other
  surfaces use, and no longer tells the operator that another page reports a
  different rate.
- `rust/src/server/dashboard/render/cache.rs`: the stale metric row label
  names the canonical share.
- `rust/src/db/repositories.rs`: the per-account and per-model cache-read
  ratio columns read the canonical helper over the canonical prompt size,
  `input_tokens + cache_read_tokens`, rather than the inline SQL expression
  that also counts the cache write.
- `rust/src/db/repositories.rs`: the stale convention comment beside the
  public weekly model projection is corrected to describe the accepted
  convention.

## 7. Ordered work packages

### Work package A — One share in the overview page

Intent: the overview card publishes the canonical share and is not called a
hit rate.

Required changes:

- The overview card value is the canonical share over the canonical prompt
  size, read from the wire-owned helper through the same projection the cache
  page already reads.
- The card title and subtext name the share and its denominator.
- The tooltip beside it states the same rule.
- The inline denominator expressions that exist only to feed this card are
  replaced by the canonical value.

Acceptance evidence:

- A stored window with a fully cached prompt and a cache write shows the same
  percentage on the overview page and on the cache page.
- No console string contains the phrase "hit rate" for this figure.
- The overview card and the overview JSON projection report the same number.

### Work package B — One share in the per-account and per-model tables

Intent: the table columns read the canonical share instead of a second SQL
derivation.

Required changes:

- The two SQL expressions are replaced by one canonical projection over the
  canonical prompt size, so the columns cannot drift from the page again.
- The rendered columns keep their current position, their current formatting,
  and their current empty-state behavior.

Acceptance evidence:

- The per-account and per-model columns show the same percentage as the
  overview card for the same stored rows.
- A deliberately reverted denominator fails a focused test.

### Work package C — The stale label and comment are corrected

Intent: no console string or comment states a convention the code no longer
follows.

Required changes:

- The cache page's metric row label names the canonical share.
- The comment beside the public weekly model projection describes the
  accepted convention.

Acceptance evidence:

- The console contains no "hit rate" label for the share.
- The corrected comment matches the convention the adjacent code applies.

## 8. Failure, cancellation, restart, contention semantics

The console is read-only and derives nothing that a failure can corrupt: a
query error renders the existing empty or error state, and no state is
persisted by this milestone. The canonical helper is a pure function over
non-negative counters and keeps its saturated arithmetic, so a malformed
stored counter cannot produce a negative or unbounded percentage. A restart
changes nothing, because the console reads stored rows and applies the same
derivation on every request. Concurrent dashboard reads are the existing
single-gate reads and are unchanged.

## 9. Compatibility and migration

No schema, storage, configuration, protocol, or dependency change. Stored
rows are not rewritten and no per-row marker is added, so the pre-change row
boundary ADR-0037 decision 5 states applies to the console figures exactly
as it applies to the published ones: a window containing pre-change rows
understates the share for that portion, and the console says so in one
sentence. The console figure changes only where it was publishing a
different number from the canonical share. No published field name changes;
the column labels keep their meaning and the metric labels are renamed only
where they named a hit rate.

## 10. Required tests

- `rust/tests/dashboard_filters.rs`: a stored window with a fully cached
  prompt and a cache write yields the same percentage in the overview
  projection, the per-account projection, the per-model projection, and the
  cache projection.
- A focused regression that fails on a deliberate revert of the denominator:
  the reverted console shows a different number from the canonical share.
- A focused regression that fails on a deliberate revert of the label: the
  console names the share and never names a hit rate.
- `rust/tests/public_site_stats_period.rs` and
  `rust/tests/usage_accounting_consumers.rs` still pass unchanged, because
  the published figure and the canonical helper are not modified here.
- `tests/tooling/test_public_stats_windows.py` still passes unchanged.
- Rust tests run serial (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test dashboard_filters -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

The whole workspace suite exceeds a single command window, so run it as one
background command and read the target totals before claiming a pass. Do not
claim commands not actually run in the closure record.

## 12. Documentation updates

- `rust/src/server/dashboard/render/overview.rs`: the tooltip and card
  subtext.
- `rust/src/db/repositories.rs`: the corrected convention comment.
- `architecture/deep-dive-dashboard.md` or the dashboard section of
  `architecture/overview.md`, if either names the console cache-read figure
  or its denominator.
- `CHANGELOG.md`: the console share correction.
- `plans/subsystems/dashboard-roadmap.md` and `plans/registry.md`: the
  M015 rows, applied in the same commit as the implementation.

## 13. Acceptance criteria

- The overview card, the per-account column, the per-model column, and the
  cache page publish the same share for the same stored rows.
- The share's denominator is the canonical prompt size, the uncached input
  plus the cache read, and it is read from the canonical helper rather than
  re-derived.
- No console surface calls the share a hit rate.
- The tooltip beside each console figure states the rule that figure follows.
- The stored-row boundary for pre-change rows is stated once on the console
  surface.
- No published field name, schema, configuration, dependency, status code,
  quota fold, settlement amount, tariff, or price changed.
- The embedded frontend assets are byte-identical.

## 14. Stop conditions

Stop and report rather than improvise when: the console cannot read the
canonical helper without a change to the wire kernel's public surface; the
canonical denominator turns out to require an ADR change rather than a code
change; the console's per-account or per-model shape would change; the fix
would require a schema migration, a configuration leaf, or a frontend asset
change; or the work expands into the public site's published figures, the
operator re-pricing path, or the wire kernel.

## 15. Closure evidence required

The closure record must carry: the exact implementation commit; the
requirement-to-evidence matrix mapping work packages A, B, and C to the
tests that pin them; the commands above with their results, labelled local
or CI; the deliberate-revert demonstration for the denominator and for the
label, each shown failing at the single point the work package claims; the
invariant, security, migration, and failure reviews; the documentation
evidence; the severity-tagged unresolved findings; the disposition; and the
registry and roadmap updates applied in the same commit.

## 16. Handoff notes

- This milestone reopens a closed subsystem roadmap. The roadmap's status
  line, its M015 body, and its §12 row are updated in the same commit as
  the implementation, and the M001-M014 history is preserved unchanged.
- The dashboard is a parity surface with a frozen Python oracle. This
  milestone changes server-rendered text and SQL, not the shipped assets, so
  the oracle divergence record stays accurate with a reason per divergence.
  If a divergence appears, record it rather than leaving it unexplained.
- The console share and the published share must agree. If a change to one
  would change the other, stop: the published figure is owned by the public
  statistics projection, not here.
- Do not touch the wire kernel, the operator re-pricing path, or the
  governance identifiers here; each belongs to its own corrective milestone.
