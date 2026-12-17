# Public Deployment Milestone 024 — Public statistics when the window is empty

Status: implemented

Repository baseline: `4d7c41dc` (branch `feat/routing-exposure-provider-family-correction`)

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-24--public-statistics-when-the-window-is-empty`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`

No new ADR is required. The milestone changes no window, source, disclosure
column, route, cache, or read budget; it makes the existing projection answer
when its window is empty.

Primary class: capability

## 1. Objective

`/site/stats` renders both published windows on an instance whose trailing
24-hour request window contains no rows, and the projection distinguishes "no
traffic in this window" from "the figures are unavailable".

## 2. Why this milestone is ready

M022 is closed and M015/M017 are closed, so the two-window page, its source
split, and its fixed-window rule are settled. No dependency is open and no
decision is missing: the defect is confined to one query and one row contract.

## 3. Current implementation evidence

- `rust/src/db/repositories.rs` — `PUBLIC_STATS_TOTALS_SQL` builds
  `ttft_summary` from a CTE and selects `ttft_summary.p50_ttft_ms` and
  `ttft_summary.p99_ttft_ms` through `FROM requests CROSS JOIN ttft_summary`.
  With no row in the window the outer aggregate has no input row, so both
  projected columns evaluate to `NULL` rather than to the CTE's `COALESCE`.
- `rust/src/db/repositories.rs` — `PublicStatsTotalsRow.p50_ttft_ms: f64` and
  `p99_ttft_ms: f64` are non-nullable, and `public_stats()` reads them with
  `row.get(7)?` / `row.get(8)?`, so `NULL` becomes a database error.
- `rust/src/server/public_site.rs` — the stats handler maps any error from
  `public_stats::cached` to the note "Statistics are temporarily unavailable;
  figures are not shown." and logs one warning.
- Live evidence on the review instance (`2026-12-05`, newest request
  `2026-12-03 19:11`): `rows_24h = 0`; the exact query returns
  `...|0.0|||0.0|0` with `NULL` at the two percentile columns; `serve.log`
  carries `WARN public statistics read failed` four times; the page serves the
  unavailable note.
- `PUBLIC_STATS_MODELS_SQL` already coalesces its joined percentiles and
  returns no row on an empty window, and the three `PUBLIC_WEEK_*` queries are
  aggregate-only over `usage_rollups` with no non-aggregated CTE column, so the
  day totals are the only failing projection. Every query must still be
  re-checked in this milestone.

## 4. Invariants that must not regress

- Both windows stay fixed: no query value, parameter, or caller input selects a
  window, a granularity, or a series bound.
- The week is still aggregated from `usage_rollups` and the day from
  `requests`; the two are never blended, and no seven-day percentile appears.
- No disclosure column returns to the projection: no provider, account, cost,
  request id, error message, or raw body.
- The process-local 60-second cache and the per-peer read budget are unchanged.
- No migration, configuration leaf, route, CSS, or browser script is added.

## 5. Scope

In scope: the day-totals query, the totals row contract, and the regression
tests that pin the empty-window and empty-database outcomes.

Out of scope: the mobile chart geometry and documentation tables (M026), any
new "no traffic" copy beyond the existing summary sentence, any change to the
percentile definition, and any loading or error-handling redesign of the page.

## 6. Required production changes

1. Make the two percentile columns non-null at the SQL boundary. Prefer
   `COALESCE(ttft_summary.p50_ttft_ms, 0.0)` and the equivalent for p99 in the
   outer SELECT, because the row contract already promises a number and every
   other numeric column in the query is coalesced. Removing the cross join in
   favour of two scalar subqueries is an acceptable alternative if it is
   simpler to read; do not do both.
2. Keep `PublicStatsTotalsRow` non-nullable. If a defensive change reads
   `Option<f64>`, it must not become a second source of truth for the
   defaulting rule: the SQL remains the authority and the test still proves the
   SQL returns a number.
3. Leave the handler's error path intact. A genuine database failure must still
   produce the unavailable note and one warning; the fix must not turn every
   error into zeros.

## 7. Ordered work packages

### Work package A — Make the day totals NULL-safe

Intent: the query returns a complete row for an empty window.

Required changes: the coalesce (or the scalar-subquery alternative) in
`PUBLIC_STATS_TOTALS_SQL`; re-read the other five public queries and record in
the closure that each is NULL-safe on an empty window.

Acceptance evidence: the exact query, run against a migrated database with no
requests, returns a row whose percentile columns are `0.0`, not empty.

### Work package B — Pin the outcome with regression tests

Intent: the class of defect cannot return without a failing test.

Required changes: a repository-level test that `public_stats()` returns `Ok`
with zero totals and `0.0` percentiles over an empty `requests` table; an
integration test in `rust/tests/public_site.rs` that the stats page answers
`200` and carries the week summary rather than the unavailable note when the
window is empty; a control test that data outside the day window still fills
the week section.

Acceptance evidence: the new tests fail on the pre-fix query and pass after it.

### Work package C — Reconcile the documentation that says otherwise

Intent: no document promises an outcome the page does not have.

Required changes: check `docs/api-reference.md`, `architecture/deep-dive-dashboard.md`,
and the M022 closure for a claim that the statistics page always renders; adjust
only if the claim is now wrong.

Acceptance evidence: a short statement in the closure that each candidate was
read and either corrected or confirmed accurate.

## 8. Failure, cancellation, restart, contention semantics

The projection is a read-only snapshot; it holds no lock and starts no task. A
restart re-derives the same row. Concurrent first traffic after a quiet period
can only add rows outside the read's own transaction, which is the existing
snapshot behavior. A real database error still reaches the unavailable note, so
the page never presents zeros as measurements when the store itself failed.

## 9. Compatibility and migration

No schema change, no migration, no configuration change, and no protocol
change. The page's URL, sections, and totals keep their names. An instance with
traffic sees identical numbers; an instance without traffic starts rendering
the week it already had.

## 10. Required tests

- Unit: `public_stats()` over a migrated database with no requests returns
  `Ok`, zero requests, zero tokens, and `0.0` for both percentiles.
- Integration (`rust/tests/public_site.rs`): the page answers `200` and carries
  the week summary, with no "temporarily unavailable" note.
- Control: a request inserted outside the 24-hour window fills the week series
  and leaves the day totals at zero.
- Negative: an injected database failure still produces the unavailable note.

Run the Rust suite serially per the repository rule.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run pytest tests/tooling/ -q --tb=short
```

Confirm the live page with an instance whose window is empty and record the
body, not a claim about it.

## 12. Documentation updates

Only where a current statement is falsified by the fix; the M022 closure and
`architecture/deep-dive-dashboard.md` are the likely places and no new
document is expected.

## 13. Acceptance criteria

- An instance with no request in the trailing 24 hours serves `/site/stats`
  with both windows rendered and no unavailable note.
- No `public statistics read failed` warning is emitted for that state.
- A genuine database failure still renders the unavailable note.
- The empty-window query returns numbers for every numeric column.
- The full verification matrix is green and no invariant above regressed.

## 14. Stop conditions

Stop and report if the fix would require a migration, a change to the published
window definitions, a new route or parameter, or a change to the cache or read
budget. Stop if the only workable fix changes the page contract (for example
making a percentile optional in the response) rather than the query.

## 15. Closure evidence required

The failing-then-passing test names, the exact query output on an empty window,
a live page body from an empty-window instance, the warning count in the log
before and after, and a statement that the other five public queries were
re-read for the same NULL class.

## 16. Handoff notes

The review instance's database is a development artefact and must not be
committed. Rust tests are serial. The stats cache is process-wide, so a focused
test that reuses the process cache can serve a stale snapshot: extend the
existing fixture rather than adding a second one.
