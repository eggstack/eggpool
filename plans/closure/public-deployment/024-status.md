# Public Deployment Milestone 024 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/public-deployment/024-public-statistics-when-the-window-is-empty.md

Source subsystem roadmap:

- plans/subsystems/public-deployment-roadmap.md#milestone-24--public-statistics-when-the-window-is-empty

Repository baseline reviewed: 4d7c41dc on branch feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378` — the M024 empty-window statistics correction and its repository and public-page regression coverage.

## 1. Executive finding

The M024 implementation is complete. The outer totals query defaults the two empty-window TTFT percentile projections to numeric zero while keeping the repository row contract non-nullable. Repository and public-page regression coverage distinguish an empty 24-hour request window with a populated rollup-backed week from a genuine database failure. A live capture on a disposable fixture returned HTTP 200 for `/site/stats`, rendered the empty day and populated week, and contained neither unavailable nor unpublished-statistics text; the public-statistics warning count was 0 before and 0 after the request. The full verification matrix and live evidence discharge the named condition, so M024 is closed. The live capture used synthetic fixture data, not a production deployment.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Empty request windows return numeric zero totals and percentiles | rust/src/db/repositories.rs::public_stats_returns_zero_totals_and_percentiles_when_requests_are_empty; direct query diagnostic | pass | Repository test returns Ok; p50 and p99 are 0.0. |
| /site/stats renders the week when the 24-hour request window is empty | rust/tests/public_site.rs::a_stats_page_renders_the_week_when_the_day_window_is_empty | pass | The response includes actual summary paragraph markup and the weekly sections, without the unavailable note. |
| Data outside the day window still populates the week and leaves day totals zero | rust/tests/public_site.rs::a_request_outside_the_day_window_populates_the_week_and_leaves_day_totals_zero | pass | Shared probe request is 26 hours old; its rollup remains in the week. |
| A genuine database failure remains distinguishable from an empty window | rust/tests/public_site.rs::a_database_failure_still_renders_the_unavailable_note; live empty-window capture | pass | Injected missing requests table yields the unavailable note, not statistics. The live empty-window request emitted 0 public-statistics read-failed warnings before and 0 after; this was not a live injected database failure. |
| Other five public statistics queries have no corresponding empty-window NULL failure | Re-read all six public statistics SQL queries in rust/src/db/repositories.rs | pass | Model/day series queries return no rows; week aggregate numeric values are coalesced or defaulted. |
| Fixed windows, sources, disclosure, cache, budget, and schema stay unchanged | Diff review; implementation-plan invariants | pass | No handler, source/window, schema, route, disclosure, cache, or budget changes. |
| Live empty-window page body and warning-count evidence | Parent-session capture on disposable runtime dir `/tmp/eggpool-m026-mobile.LDz7Jk` (`public-invited`, `127.0.0.1:11887`, database `/tmp/eggpool-m026-mobile.LDz7Jk/usage.sqlite3`, rebuilt `rust/target/debug/eggpool`); `GET /site/stats` | pass | Fixture prechecks: trailing-24-hour requests 0, trailing-7-day rollups 1, `stats_enabled` 1; the single request row had been aged by 26 hours. HTTP 200, 28,097-byte body. Day: requests/successes/errors/input/output/average latency/p50/p99 all 0, TPS 0.00, distinct models 0, and no per-model statistics. Week: requests 1, errors 0, input 123, output 456, cache reads/writes 0, cache-read share 0.0%, TPS 1824.00, distinct models 1; `m026-fixture-model` has 1 request and 100.0% share. Summary: “Over the trailing 7 days this instance served 1 requests across 1 models, with 0 errors.” Generated at 2026-12-05 10:46:14 UTC. Neither unavailable nor unpublished-statistics text appeared; warning counts were 0 before and 0 after. Synthetic fixture data; not a production deployment. |

## 3. Production implementation evidence

- rust/src/db/repositories.rs: PUBLIC_STATS_TOTALS_SQL applies COALESCE(..., 0.0) to the outer p50 and p99 projections. PublicStatsTotalsRow remains non-nullable. The repository regression checks zero values across the empty snapshot and prints the raw SQL row.
- rust/tests/public_site.rs: the shared probe request is 26 hours old while the rollup remains within the week; page tests cover the empty-day/populated-week outcome, the outside-day control, and the genuine database-failure path. Assertions for the weekly summary and chart now require rendered <p> and <rect> markup rather than CSS selector text.
- plans/implementation/public-deployment/024-public-statistics-when-the-window-is-empty.md: status is implemented.
- No handler or schema change was needed. No documentation edits were required (see section 9a).

## 4. Verification executed

### Commands run

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
~~~

### Results

- `cargo fmt --all -- --check`: exit 0.
- Strict workspace Clippy, default features: exit 0.
- Strict workspace Clippy, `--no-default-features`: exit 0.
- Workspace `cargo check --no-default-features`: exit 0.
- Full serial workspace suite (`--no-fail-fast -- --test-threads=1`): exit 0; 109 test-result lines; 1661 passed, 0 failed, 2 ignored.
- Tooling suite (`uv run pytest tests/tooling/ -q --tb=short`): exit 0; 384 passed, 1 skipped.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0; 91 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: exit 0; All checks passed!
- `uv run pyright scripts/`: exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run python scripts/validate_release_docs.py`: exit 0; `{"docs_checked": 7, "production_release": "published 0.8.3", "python_reference": "historical external artifacts", "status": "pass", "targets": ["linux-aarch64","linux-x86_64","macos-arm64"], "version": "0.8.3"}`.

### Focused implementation commands run

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all
cargo test --manifest-path rust/Cargo.toml --lib public_stats_returns_zero_totals_and_percentiles_when_requests_are_empty -- --test-threads=1 --nocapture
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
~~~

### Focused implementation results

- Formatting completed successfully (exit 0).
- Repository regression: 1 passed, 0 failed; 410 filtered out. The observed raw PUBLIC_STATS_TOTALS_SQL row was ("2026-12-05 08:22:50", 0, 0, 0, 0, 0, 0.0, 0.0, 0.0, 0.0, 0). In the selected column order, every numeric value is numeric zero, including both TTFT percentiles.
- Final serial public_site target: 53 passed, 0 failed, 0 ignored.
- Strict workspace Clippy completed successfully with -D warnings (exit 0).
- Red-to-green evidence: before the SQL fix, public_stats_returns_zero_totals_and_percentiles_when_requests_are_empty failed with InvalidColumnType(7, "p50_ttft_ms", Null). a_request_outside_the_day_window_populates_the_week_and_leaves_day_totals_zero and a_stats_page_renders_the_week_when_the_day_window_is_empty both failed because the page rendered the unavailable note. After the fix, the final repository test and all 53 public-site tests pass.
- An intermediate test iteration had one CSS-selector false-positive assertion failure (52 passed, 1 failed); it was narrowed to rendered markup. The final full target is green. The parent’s full workspace and tooling results are recorded above.

## 5. Invariant review

- The day remains a fixed 24-hour request-backed projection; the week remains a fixed rollup-backed projection. Neither window is caller-controlled or blended.
- No disclosure fields, route, configuration, cache, read budget, CSS, script, or migration were changed.
- The non-nullable percentile row contract remains intact; SQL is the source of the zero default.
- The handler’s database-error branch remains unchanged, so a failed read is not represented as measured zero traffic.

## 6. Failure and recovery review

The injected database failure test drops requests and verifies the response keeps the existing unavailable note and omits statistics. In the separate live empty-window capture, the public-statistics read-failed warning count was 0 before the request and 0 after it; this does not represent a live injected database failure. No retry, persistence, task, cancellation, cache, or restart behavior changed.

## 7. Migration and compatibility review

No schema or migration change. The SQL now returns numeric percentile defaults for an empty request window; populated windows retain the existing percentile calculation and API/page shape. No configuration or protocol behavior changed.

## 8. Security review

The query projection and disclosure boundary are unchanged apart from empty-window defaulting. The public-site tests continue to cover absence of operator-identifying probe facts. No credentials, private request data, or runtime logs were added to the record.

## 9. Documentation and operations

The three documentation candidates named in the implementation plan were reviewed. No statement requiring correction was found. A live body/log check was performed against a disposable instance in `/tmp` using synthetic request/rollup data: the captured `/site/stats` response was HTTP 200 and the warning count was 0 before and 0 after. This was not a production deployment; the fixture instance was stopped and its runtime directory removed.

### 9a. Documentation deltas

No required documentation deltas. docs/api-reference.md describes the fixed windows and their sources without promising successful rendering for an empty request window; architecture/deep-dive-dashboard.md covers the authenticated dashboard rather than this public-page outcome; and the M022 closure (plans/closure/public-deployment/022-status.md) describes an empty rollup-backed week with the request-backed day unchanged, not an empty day request window.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| None | No unresolved implementation, security, migration, or high-severity finding was identified. The live evidence came from a disposable fixture under `/tmp` with a synthetic request/rollup row, not a production deployment. | No production deployment was independently observed; the fixture capture verifies the recorded empty-day/populated-week behavior without leaving a milestone finding. | No corrective action. |

## 11. Roadmap disposition

M024 is closed; the next dependency may proceed. Implementation, the full verification matrix, and the live empty-window fixture capture support closure. The live capture used synthetic data on a disposable instance and does not represent a production deployment. The parent session reconciled the registry and roadmap status for M024 in the same change set. No milestone finding remains open.

## 12. Registry updates

The implementation-plan status line is implemented. The parent session reconciled `plans/registry.md` and the `## 12. Milestone status` cell for M024 in `plans/subsystems/public-deployment-roadmap.md` in the same change set. This worker did not edit either shared status surface.
