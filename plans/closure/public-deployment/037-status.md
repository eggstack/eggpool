# Public Deployment Milestone 037 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/037-market-share-by-provider.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-37--market-share-by-provider`

Repository baseline reviewed: 22ba1a4c on branch feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- b41c7498 — registered the nine deferred plans as blocked.
- 585a089f — accepted ADR-0031 through ADR-0034.
- 3aeafff3 — activated the nine plans and registered roadmap dependencies, milestone rows, and registry entries.
- 4558a1eb — added storage and asset groundwork, including migrations v83/v84, latency histogram support, and the bundled country index.
- c6ba71d0 — implemented the public statistics period machinery and disclosure projections.
- 9c4b8dd1 — corrected the persistence roadmap schema census to migrations v1-v84.
- 23810d21 — added tooling guards for the period, disclosure family, model routes, and histogram.
- 6371f876 — completed the public surface, guards, documentation, and revised legacy expectations.
- 22ba1a4c — corrective pass: publishes open-tail quantiles as marked lower bounds, updates the documentation, and keys cached projections by database identity to separate databases.

## 1. Executive finding
Milestone 037 closes with provider share published as an aggregate-backed percentage of period requests, without model- or account-level breakdown. Providers below one percent join Other providers; exactly one percent may be named. ADR-0035 is accepted and qualifies ADR-0032 decision 3 by reading its window list as the aggregate-backed periods in ADR-0031's vocabulary: 2d, 7d, 14d, and 30d. Request-backed periods publish no provider share. The share measure, aggregate-store derivation, and disclosure rule are unchanged. Live captures of the seven- and thirty-day panels are recorded in section 4.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Compute provider share from the aggregate store as a percentage of window requests; do not publish model or account breakdowns. | rust/src/db/repositories.rs:2711-2735; tests/tooling/test_public_stats_disclosure_family.py:57-107 | pass | The dedicated provider query groups by provider_id only. |
| Group shares below one percent as Other providers; exactly one percent may be named. | rust/src/public_stats.rs provider projection; rust/tests/public_site_stats_period.rs:757-788; tests/tooling/test_public_stats_disclosure_family.py:108-158 | pass | Threshold behavior is exercised on both sides of the boundary. |
| Keep provider_id forbidden outside the single share query and keep request-backed periods free of provider share. | tests/tooling/test_public_stats_disclosure_family.py:57-107; rust/src/server/public_site.rs:2297-2298 | pass | Renderer adds the panel only for UsageRollups source periods. |
| Reconcile the published period set with ADR-0032's “week and month windows” wording. | Accepted ADR-0035 qualifies ADR-0032 decision 3 using ADR-0031's aggregate-backed period vocabulary; docs/api-reference.md:277-280; CHANGELOG.md:403-405 | pass | Provider share follows aggregate-backed periods 2d, 7d, 14d, and 30d; request-backed periods publish none. |

## 3. Production implementation evidence

rust/src/db/repositories.rs defines PUBLIC_PERIOD_PROVIDER_SHARES_SQL at line 2711 as the sole public query selecting provider_id. The query is executed as an aggregate share; rust/src/public_stats.rs applies the strict below-one-percent grouping rule. rust/src/server/public_site.rs renders provider shares only when the selected source is UsageRollups at lines 2297-2298 and renders the grouped state at lines 2549-2572. docs/api-reference.md:277-280 explicitly names 2d, 7d, 14d, and 30d. This closure interprets M037's implementation scope as all aggregate-backed periods in M035, while recording that ADR-0032 itself names only week and month.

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

In-repository evidence for the provider-share display includes the aggregate-only
query at `rust/src/db/repositories.rs:2711-2735`, the public-query and threshold
guard at `tests/tooling/test_public_stats_disclosure_family.py:57-158`, and the
boundary integration test at `rust/tests/public_site_stats_period.rs:757-788`.
The renderer includes provider share only for rollup-backed periods
(`rust/src/server/public_site.rs:2297-2298`).

The local served-page captures, taken on 2026-12-09, showed the seven-day panel
with opencode-go 332 (70.8%), egress-eu 122 (26.0%), tier2-cn 10 (2.1%), and
tiny-ie 5 (1.1%). The thirty-day panel showed opencode-go 770 (74.8%), egress-eu
245 (23.8%), and Other providers 15 (1.5%); its author-share panel showed
Unmapped models 154 (15.0%), Moonshot AI 246 (23.9%), and Zhipu AI 630 (61.2%).
The 30-day desktop and phone screenshots also show the selected 30-day stats
page. The local capture files are not retained in the change set because the
untracked `artifacts/` tree is a development artefact never included in a change
set (M043's plan,
`plans/implementation/public-deployment/043-a-percentile-over-the-thirty-day-window.md:324-325`).
These local captures were inspected, not newly generated by this correction.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| Provider share is aggregate-backed and has no model/account breakdown. | SQL at rust/src/db/repositories.rs:2711-2735; guard at tests/tooling/test_public_stats_disclosure_family.py:57-107. |
| Providers below one percent are combined, while exactly one percent remains nameable. | Projection guard at tests/tooling/test_public_stats_disclosure_family.py:108-158; integration assertions at rust/tests/public_site_stats_period.rs:757-788. |
| provider_id remains prohibited from every public query except the provider-share query; legacy provider-free projections stay unchanged. | Allowlist test at tests/tooling/test_public_stats_disclosure_family.py:57-107; existing period guards at tests/tooling/test_public_stats_windows.py:44-65. |
| No provider share is added to request-backed periods. | Source check at rust/src/server/public_site.rs:2297-2298; API reference at docs/api-reference.md:277-280. |
| Disclosure windows are precisely described. | Accepted ADR-0035 qualifies ADR-0032 decision 3: provider share follows aggregate-backed periods 2d, 7d, 14d, and 30d, and request-backed periods publish none. |

## 6. Failure and recovery review

The query is read-only and uses the existing aggregate store. A period whose source read fails follows the existing unavailable/no-figures page state; no partial writes or recovery action are required. Empty provider-share results use the existing empty state. The one-percent grouping is applied before rendering, and the public read budget and single-flight period cache remain in force.

## 7. Migration and compatibility review

No migration is required because usage_rollups already carries provider_id. The provider-free week/month projections remain separate and unchanged; provider_id is admitted only in PUBLIC_PERIOD_PROVIDER_SHARES_SQL. No new configuration leaf, stored state, or route is introduced. Section 4 records the executed full serial workspace suite result.

## 8. Security review
The disclosure is an aggregate request share only, not provider inventory by model or account. The dedicated query is the sole provider_id exception in the public-query guard. Every share below one percent is grouped into Other providers. Accepted ADR-0035 qualifies ADR-0032 decision 3 by reading its window list as ADR-0031's aggregate-backed period vocabulary; this leaves the measure, aggregate-store derivation, and disclosure rule unchanged.

## 9. Documentation and operations
The API reference documents provider share for aggregate-backed periods 2d, 7d, 14d, and 30d at docs/api-reference.md:277-280; CHANGELOG.md:403-405 repeats that scope. Accepted ADR-0035 qualifies ADR-0032 decision 3 consistently with ADR-0031's period vocabulary. The checks listed in section 4 include release-document validation. No operator procedure or migration is added.

## 10. Unresolved findings
| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | ADR-0032 decision 3 described provider share for “the week and month windows,” while the implementation publishes it for all aggregate-backed periods. | The earlier wording did not expressly name 2d and 14d. | None remains. Accepted ADR-0035 qualifies decision 3 by reading the window list as ADR-0031's aggregate-backed periods (2d, 7d, 14d, and 30d); request-backed periods publish no provider share. The measure, aggregate-store derivation, and disclosure rule are unchanged. |
| low | The process-local period and statistics caches were keyed by period rather than database identity. | Two test databases in one process could receive each other's cached read. | None remains. The corrective commit keys every entry by `database.config().path`, treats another database's entry as a miss, and adds `the_period_cache_separates_one_database_from_another`; this is production-neutral because one process serves one database. |

The findings are closed; nothing remains outstanding.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 11. Roadmap disposition
Milestone 037 closes, and the next dependency may proceed. The provider-share projection, threshold, aggregate-only query boundary, and four aggregate-backed periods are complete. ADR-0035 qualifies ADR-0032 decision 3 without changing the share measure, aggregate-store derivation, or disclosure rule. The request-backed period remains without provider share.

## 12. Registry updates
Applied in the same commit as this record:

- `plans/registry.md`: the M037 dependency-ready implementation-plans row, with the status `implemented`; its recently closed row; the public-deployment subsystem row's closed range, which now reads M011-M043; the most-recently-closed summary sentence naming the aggregate-backed provider-share window and its unchanged disclosure rule; and a registration paragraph dated 2026-12-09 for M037.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 37's body and its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/037-market-share-by-provider.md`: the plan, whose status is `implemented`.
