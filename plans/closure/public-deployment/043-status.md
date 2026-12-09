# Public Deployment Milestone 043 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/public-deployment/043-a-percentile-over-the-thirty-day-window.md

Source subsystem roadmap:

- plans/subsystems/public-deployment-roadmap.md#milestone-43--a-percentile-over-the-thirty-day-window

Repository baseline reviewed: `22ba1a4c` on feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- 4558a1eb — storage groundwork for the rollup histogram.
- c6ba71d0 — period and disclosure projections.
- 23810d21 — histogram and boundary guards.
- 6371f876 — landed the thirty-day percentile capability.
- 22ba1a4c — corrective pass: publishes open-tail quantiles as marked lower bounds, updates the documentation, and keys cached projections by database identity to separate databases.

## 1. Executive finding
Milestone 043 is closed. A quantile whose rank falls in the histogram's
open-ended band has no upper bound, so the projection publishes it as a lower
bound and marks it as one. The page states the histogram's widest finite band
as the resolution and says that resolution does not bound an open-band figure.
Accepted ADR-0035 qualifies ADR-0034 decision 4 without rewriting it. A local
rebuilt-instance capture taken on 2026-12-09 showed the published labels,
figures, resolution, and explanatory note; it was not retained because
`artifacts/` is a development artefact. The retained markup assertion is
`rust/tests/public_site_stats_period.rs::an_open_ended_quantile_is_published_as_a_lower_bound`.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Publish p50/p99 over first-byte time with fixed additive histogram | rust/src/public_latency.rs:12-42; rust/assets/db/migrations/0084_usage_rollup_latency_histogram.sql:1-23 | pass | Eleven code-owned counters; last bucket is open-ended. |
| Read month from rollups, not the 30-day request log | rust/src/db/repositories.rs:2766-2784; tests/tooling/test_public_stats_latency_histogram.py | pass | Fixed trailing-30-day rollup aggregation is parameter-free. |
| Write histogram counters atomically with existing rollup counters | rust/src/operations/metrics.rs:448-490 | pass | The upsert and all bucket values run inside one transaction. |
| Publish an estimate whose resolution bounds it | `rust/src/public_latency.rs::latency_bucket_is_open`; `rust/src/public_stats.rs::PublicQuantileEstimate`; `rust/src/server/public_site.rs::render_period_latency` | pass | Finite-band estimates carry the stated resolution; a quantile in the open band is marked as a lower bound and is not claimed to be bounded by resolution. |
| Preserve exact day percentiles and keep periods separate | rust/tests/public_site_stats_period.rs:500-635, 1019-1082 | pass | Day remains request-backed and exact; month uses its separate histogram projection. |
| Empty histogram publishes no percentile and states why | `rust/src/server/public_site.rs::render_period_latency`; `rust/tests/public_site_stats_period.rs` | pass | The renderer states the empty condition; the Rust target covers the empty state. |

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 3. Production implementation evidence
Migration 0084 adds eleven default-zero columns without changing the existing key. `metrics::flush` binds the histogram in the existing transaction; the month query sums those columns from `usage_rollups`. `latency_bucket_is_open` identifies the histogram's open-ended bucket. The percentile projection returns `PublicQuantileEstimate { ms, lower_bound_only }`; the open-band rank sets `lower_bound_only`, while `PublicLatencyPercentiles` carries the histogram resolution. `render_period_latency` labels estimates and marks an open-band figure “at least,” with a note that the open band has no upper bound and the resolution does not bound that figure. The methodology now defines estimated time to first token as an estimated p50 and p99 from the aggregate histogram, with its widest finite band as resolution and open-band figures as lower bounds. `docs/api-reference.md` and `CHANGELOG.md` state this bounded/lower-bound distinction. See rust/assets/db/migrations/0084_usage_rollup_latency_histogram.sql, rust/src/operations/metrics.rs, rust/src/db/repositories.rs, rust/src/public_latency.rs, rust/src/public_stats.rs, and rust/src/server/public_site.rs.

## 4. Verification executed
### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

### Results

Executed in this session: formatting, default and no-default strict Clippy, no-default-features check, Ruff format/check, Pyright, and release-document validation passed. The serial Rust workspace suite passed 1,780 tests with 0 failures and 2 ignored across 117 test binaries; the tooling suite reported 429 passed and 1 skipped.

### Live capture

A local rebuilt thirty-day capture taken on 2026-12-09 showed `Estimated p50
(ms)` 100, `Estimated p99 (ms, at least)` 10000, and `Histogram resolution
(ms)` 5000. It also showed the note that a figure marked “at least” comes from
the open-ended band, which has no upper bound, and is not bounded by the
resolution. The capture was not retained because `artifacts/` is a development
artefact. The in-repository rendered-markup regression is
`rust/tests/public_site_stats_period.rs::an_open_ended_quantile_is_published_as_a_lower_bound`.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 5. Invariant review
The rollup store remains bounded, additive, and free of per-request observations; the month percentile does not scan requests; exact day values remain separate; the histogram adds no identifying key dimension. The estimate invariant now holds for every rank: finite-band figures are estimates with the stated resolution, while a rank in the open band is explicitly marked lower-bound-only and is not claimed to have an upper bound from resolution. Empty histograms publish no percentile and state why.

## 6. Failure and recovery review
A zero-count histogram yields no percentile, and the renderer states the reason. Rows predating migration 0084 begin with zero histogram counters and cannot recover historical distributions. A failed period read follows the existing omit-figures path. The open tail is no longer a representation or publication defect; it is a stated bound kind, marked as a lower bound without an upper bound.

## 7. Migration and compatibility review
The migration is additive and leaves prior migration files and existing counter meanings unchanged. MigrationRunner validates embedded checksums before applying migrations (rust/src/db/migrations.rs:41-56). The workspace suite, including the open-tail regression coverage, passed as recorded in section 4.

## 8. Security review

Histogram values are aggregate counters keyed by the pre-existing rollup dimensions; no request body, identity, credential, or individual observation is retained. The month read remains a fixed bounded aggregate query.

## 9. Documentation and operations
The API reference and CHANGELOG.md now state the distinction between figures from finite bands and lower-bound-only figures from the open band; the former claim that every published figure is at or below its bound is gone. The methodology names the histogram's widest finite band as its resolution and explains that it does not bound an open-band figure. Accepted ADR-0035 qualifies ADR-0034 decision 4 without rewriting it. No operator recovery action is required.

## 10. Unresolved findings

No findings remain outstanding for M043; the open-tail publication and cache-
isolation findings below are closed.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| high | A p50 or p99 rank in the open-ended bucket was published as 10,000 ms without stating that it has no upper bound. | Tail figures could be materially understated and falsely described as upper bounds. | Resolved. The publication rule now marks an open-band estimate as a lower bound; `latency_bucket_is_open` and `PublicQuantileEstimate.lower_bound_only` implement the distinction, and the regression test covers an open-band rank. Accepted ADR-0035 qualifies ADR-0034 decision 4 rather than rewriting it; the methodology, API reference, and changelog are consistent. |
| low | The process-local period and statistics caches were keyed by period rather than database identity. | Two test databases in one process could receive each other's cached read. | Resolved by the corrective commit: every cache entry is keyed by `database.config().path`, a different database is a miss, and `the_period_cache_separates_one_database_from_another` covers the separation. This is production-neutral because one process serves one database. |

## 11. Roadmap disposition
Milestone 043 closes. The quantile projection and renderer distinguish
finite-band estimates from open-band lower bounds, and regression tests cover
the corrected publication rule. The local capture taken 2026-12-09 is described
in section 4; it was not retained because `artifacts/` is a development artefact.
Roadmap row 43 reads `closed`, and the implementation plan status is
`implemented`.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 12. Registry updates
Applied in the same commit as this record:

- `plans/registry.md`: the M043 dependency-ready implementation-plans row, with the status `implemented`; its recently closed row; the public-deployment subsystem row's closed range, which now reads M011-M043; the most-recently-closed summary sentence naming the thirty-day histogram percentile with explicit open-tail lower-bound publication; and a registration paragraph dated 2026-12-09 for M043.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 43's body and its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/043-a-percentile-over-the-thirty-day-window.md`: the plan, whose status is `implemented`.
