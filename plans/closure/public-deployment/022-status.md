# Public Deployment Milestone 022 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/022-rollup-week-and-request-day-on-the-public-statistics-page.md`

Source decision record:

- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (accepted; extends ADR-0017 and ADR-0019 with a second window and a second
  source, superseding neither)

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-22--a-rollup-backed-week-and-a-request-backed-day-on-the-public-statistics-page`

Repository baseline reviewed: `d2559775` on branch
`feat/routing-exposure-provider-family-correction`, plus the uncommitted M021 and
M022 change sets on the working tree.

Implementation commits or pull requests:

- None. The work is uncommitted on the working tree at the baseline above. No
  commit was requested for these milestones.

## 1. Executive finding

`/site/stats` published one fixed 24-hour window read from `requests`. On a small
instance a day is a handful of rows and the page read as empty, while the
aggregate store built for multi-day analytics — `usage_rollups`, written since
migration 0032 and already serving the console's own charts — was unread.

The page now publishes **two labelled windows**, each from the store built for its
job. *Last 7 days* is aggregated from `usage_rollups`, summing away every key
dimension except the model: request and error counts, input, output, cache-read,
and cache-write tokens, a cache read share, output tokens per second, the
distinct-model count, a daily series, and at most 25 per-model rows each carrying
its share of the week. *Last 24 hours* keeps the request-backed queries
untouched, because the aggregate store keeps sums and not a distribution and
therefore cannot produce the median or the 99th-percentile time to first token
the page already published.

**No published fact was removed.** That constraint is what decided the design:
widen everything onto the rollups and the page loses its percentiles; widen
everything onto `requests` and the public page becomes a seven-day raw scan of
the very table the aggregate store exists to avoid. ADR-0024 records the split
rather than letting the implementation pick whichever was easier.

**The three ratio-style facts are defined, not implied.** Cache share is
cache-read tokens over input plus cache-read, because providers disagree about
whether an input count already contains a cache read, and it is never called a
hit rate. A model's share is its requests over the week's requests. Tokens per
second stays output tokens over summed upstream latency, the definition the day
already used. All three are unit-tested at a zero denominator.

**The page gained no parameter.** No period, granularity, or share toggle exists.
ADR-0017's fixed-window rule becomes two fixed windows, and the guard fails a
handler that reads a query value.

## 2. Requirement-to-evidence matrix

| Exit condition | Evidence |
|---|---|
| The page carries *Last 7 days* and *Last 24 hours*, and no figure appears without its window | `render_week_metrics`/`render_week_chart`/`render_week_models` head the week; the day's own cards are headed *Last 24 hours* and *By model, last 24 hours*; `rust/tests/public_site.rs::the_stats_page_publishes_the_summary_the_freshness_line_and_the_chart` asserts both |
| The week comes from `usage_rollups` | `PUBLIC_WEEK_TOTALS_SQL`, `PUBLIC_WEEK_MODELS_SQL`, `PUBLIC_WEEK_SERIES_SQL`; `tests/tooling/test_public_stats_windows.py::test_the_week_reads_the_aggregate_store` |
| The day keeps the percentiles, and its SQL is unchanged | the three `PUBLIC_STATS_*` constants are untouched; `::test_the_day_keeps_the_percentiles_it_publishes` asserts `FROM requests`, `p50_ttft_ms`, `p99_ttft_ms`, and the 24-hour bound |
| The leaderboard carries each model's share of the week | `PublicWeekModel::share_pct` from `share_pct`; `render_week_models` renders the Share column |
| The cache share is published as cache-read over input plus cache-read | `cache_read_share_pct`; the integration test asserts `75.0%` for 300 cache-read against 100 input tokens |
| No provider, account, cost, request identity, or geography appears | `::test_the_week_names_no_forbidden_column`; the week unit test's forbidden-column sweep; the existing day disclosure tests |
| No query parameter changes a window, a granularity, or a bound | `::test_neither_window_is_caller_controlled` scans the handler for `Query<`, `query_string`, `period`, `granularity`, and `window=` |
| An empty week renders empty and the day still renders | `render_week_metrics`/`render_week_models` render zero and an explanatory line; the week queries return no rows rather than failing |
| A `local` instance is behaviourally identical | no route, gate, profile, or configuration change; the workspace checks and lints with and without the default feature set, and the suite passes with it |

### Defects found during closure and fixed

1. **The day's hourly chart was briefly orphaned.** Rewiring `render_stats`
   around the week left `render_stats_chart` and `hour_label` unused, which
   strict Clippy rejects as dead code. The fix was not a deletion: the hourly
   chart is a published view, so the day block kept it and the warning
   disappeared.
2. **The chart renderer was coupled to one struct.** `build_stats_chart` took
   `&PublicStats` and read its `series` field, so a week could not reuse it. It
   now takes a series slice, an accessible label, and a label formatter; the day
   passes `hour_label` and the week passes `day_label`. One geometry
   implementation serves both charts.
3. **The new guard asserted the ratio was rendered from the function.** It is
   not: the repository computes `cache_read_share_pct` once and the page renders
   the field. The guard now checks both halves in the places they belong.

## 3. Production implementation evidence

| File | What it now owns |
|---|---|
| `rust/src/db/repositories.rs` | `PUBLIC_WEEK_TOTALS_SQL`, `PUBLIC_WEEK_MODELS_SQL`, `PUBLIC_WEEK_SERIES_SQL`, the three week row structs, and the week payload built in `public_stats()` |
| `rust/src/public_stats.rs` | `PUBLIC_WEEK_WINDOW_SECONDS`, `PublicWeek`, `PublicWeekTotals`, `PublicWeekModel`, `PublicWeekDay`, and the two pure ratio helpers `share_pct` and `cache_read_share_pct` |
| `rust/src/server/public_site.rs` | `render_week_summary`, `render_week_metrics`, `render_week_chart`, `render_week_models`, `day_label`, and the generalized `build_stats_chart`; the day cards renamed to state their window |
| `rust/tests/public_site.rs` | the probe fixture now writes one rollup row, and the stats test asserts both windows and the cache share |
| `tests/tooling/test_public_stats_windows.py` | seven guards over the two sources, the untouched day SQL, the absent parameter, and the absent configuration leaf |

No migration, no configuration leaf, no stored state, no new route, and no CSS
change: the week reuses the existing metric, table, and chart vocabulary.

## 4. Verification commands and results

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0, no diff |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo check --workspace --all-targets --no-default-features` | exit 0 |
| `cargo clippy --workspace --all-targets --no-default-features -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 107 test binaries, 1614 passed, 0 failed |
| `uv run ruff format --check scripts/ tests/tooling/` | 89 files already formatted |
| `uv run ruff check scripts/ tests/tooling/` | all checks passed |
| `uv run pyright scripts/` | 0 errors, 0 warnings |
| `uv run pytest tests/tooling/ -q` | 362 passed, 1 skipped |
| `uv run python scripts/validate_release_docs.py` | pass, 7 documents checked |

The targets this milestone changed carry their own evidence inside that run:
`tests/public_site.rs` 45 passed and `tests/public_site_content.rs` 17 passed,
each with 0 failed, and `tests/tooling/test_public_stats_windows.py` contributes
seven of the tooling checks.

Every line above was run on the final tree — after the closure record, the
governance edits, and the two-window guard were written — rather than carried
over from the focused runs made while implementing.

Nothing here claims a browser session. The page is evidenced by the rendered
response body the integration test asserts, which is the artefact a visitor
receives.

Three defects were found during closure rather than by reading the diff: the
day's hourly chart was briefly orphaned by the rewiring and was restored, the
chart renderer had to be decoupled from a single struct so both windows share
one geometry implementation, and the new guard asserted the cache ratio was
rendered from its function when the page renders the computed field. All three
are recorded in section 2 and fixed before this run.

## 5. Invariant review

- The public surface is mounted only under an operator-public deployment
  profile and `/site/stats` stays out of `is_unconditionally_public`.
- Neither projection selects `provider_id`, `account_id`,
  `cost_microdollars`, a request id, an error message, or an account name; the
  week's SQL is asserted against an allowlist of forbidden columns.
- No published fact was removed: the day's totals, per-model rows, hourly
  series, and percentiles are the same queries and the same rendering.
- Neither window is caller-controlled, and the series is bounded at 25 models in
  both.
- The 60-second single-flight cache and the 60-reads-per-minute per-peer budget
  are unchanged; the week adds one indexed aggregate per refresh, not one per
  request.
- The page stays script-free with its content security policy, and both charts
  are server-rendered inline SVG.
- `local` mounts none of it.

## 6. Failure and recovery review

- A failed week read omits the week and keeps the day; a failed day read
  degrades exactly as before. Both paths log a secret-free warning.
- An instance with empty rollups renders a zero week and an explanatory line,
  and its day is unchanged. That is the truthful degradation ADR-0024 records.
- A day with no traffic produces no column rather than a fabricated zero bar.
- No new task, lock, writer, or retry loop was introduced; a restart only empties
  the process cache.

## 7. Migration and compatibility review

No migration and no configuration leaf. `usage_rollups` and its writer already
existed, and the retention setting is unchanged. An upgrading instance sees a new
week block and its existing day under explicit headings; nothing it published
before disappeared, and nothing it publishes now is caller-selectable.

## 8. Security review

- No new unauthenticated route, no new request field, no new stored secret, and
  no new outbound call.
- Aggregating across provider and account is the safe direction: a sum over every
  provider reveals less than any per-provider row, and the projection never
  selects the dimensions it sums away.
- The week bounds its own cost: one indexed aggregate over the fixed window, at
  most 25 model rows, at most 25 series models, served from the existing cache
  behind the existing read budget.
- The page remains script-free with the same content security policy and
  `x-frame-options: DENY`.

## 9. Documentation and operations

- `docs/api-reference.md` gains a *Public statistics* section stating both
  windows, both sources, the ratio definition, and the absence of a parameter.
- `docs/deployment.md` documents what the week publishes, that it depends on the
  rollup flush, and why the percentiles stay request-backed.
- `architecture/deep-dive-database.md` and
  `architecture/deep-dive-on-prem-user-access.md` state the two-source split.
- `AGENTS.md` states the rule as a convention, including the two
  prohibitions — no seven-day request scan, no day SQL on the aggregate store.
- `CHANGELOG.md` carries the milestone under Unreleased.
- Guards: `tests/tooling/test_public_stats_windows.py` (seven checks).

## 10. Unresolved findings

- **The week depends on the rollup flush task.** An instance whose rollups are
  empty, or whose `metrics.write_mode` never writes them, publishes a zero week.
  The page is truthful and the day still works, but the headline figure is only
  as good as that task. A future milestone that wants the week without the flush
  would have to change the writer, which this record does not do.
- **Rollup lag is published, not hidden.** The freshness line says the week is
  built from aggregates that are flushed periodically. The interval itself is
  operator configuration and is deliberately not printed.
- **A day without traffic has no column.** The chart stacks the buckets that
  carry traffic, so a quiet Tuesday is absent rather than drawn as zero. A
  fitted axis with empty buckets would be a chart change and is not claimed.
- **The week has no percentiles, deliberately.** ADR-0024 records the trade: a
  seven-day percentile needs either distribution counters in the rollup writer
  or a bounded request scan.
- **The statistics tests share one fixture because the cache is process-wide.**
  Adding a second fixture that writes different probe rows would make the binary
  order-dependent; the harness note in `rust/tests/public_site.rs` says so, and
  the week fixture was added to the existing probe rather than beside it.

## 11. Roadmap disposition

M022 is closed. The public-deployment roadmap stays `closing`. Nothing was
promoted: M008 keeps its operational hardware dependency, M010 keeps its
operator-billing-service evidence dependency, and the already-ready M011 and M013
are unaffected. No plan outside this subsystem declares M022 as a dependency, so
no other milestone changed status.

## 12. Registry updates

- `plans/registry.md` adds the M022 milestone row, extends the public-deployment
  subsystem summary with the M022 outcome, and records the dated closure audit
  paragraph below the M021 one.
- `plans/subsystems/public-deployment-roadmap.md` moves the Milestone 22 row from
  `ready` to `closed` with this record.
- `plans/implementation/public-deployment/022-rollup-week-and-request-day-on-the-public-statistics-page.md`
  moves from `ready` to `implemented`.
