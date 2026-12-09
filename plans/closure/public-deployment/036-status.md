# Public Deployment Milestone 036 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/036-unique-users-and-weekly-retention.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-36--unique-users-and-weekly-retention`

Repository baseline reviewed: `22ba1a4c` on branch feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- b41c7498 — registered the nine deferred plans as blocked.
- 585a089f — accepted ADR-0031 through ADR-0034.
- 3aeafff3 — activated the nine plans and registered roadmap dependencies, milestone rows, and registry entries.
- 4558a1eb — added storage and asset groundwork, including migrations v83/v84, latency histogram support, and the bundled country index.
- c6ba71d0 — implemented the public statistics period machinery and disclosure projections.
- 9c4b8dd1 — corrected the persistence roadmap schema census to migrations v1-v84.
- 23810d21 — added tooling guards for the period, disclosure family, model routes, and histogram.
- 6371f876 — completed the public surface, guards, documentation, and revised legacy expectations.
- `22ba1a4c` — the corrective pass: the M043 open-ended quantile is published as a lower bound rather than an upper bound, ADR-0035 qualifies ADR-0032 decision 3 and ADR-0034 decision 4, and the public statistics period cache is keyed by the database identity as well as the period, so a projection computed for one database is never served for another.

## 1. Executive finding

Both member-derived figures are implemented as fixed, bounded request-backed projections. The 24-hour distinct-member count excludes NULL shared-key identities; the trailing 30-day retention cohort is its first seven days. Each figure is withheld below five members rather than published as zero or a smaller identifying count. Focused threshold and disclosure tests passed in this session, and the shared evidence brief reports the broader suite green. No unresolved M036-specific finding remains.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Count distinct members only over the fixed trailing 24 hours; exclude NULL shared-key identities. | rust/src/db/repositories.rs:2742-2748; tests/tooling/test_public_stats_disclosure_family.py:108-158 | pass | The query counts distinct user_id and excludes NULL identities; the count is not caller-window-controlled. |
| Withhold the member count below five; publish at five or above without an identity or member row. | rust/src/db/repositories.rs:3540-3545; rust/src/server/public_site.rs:2480-2486; rust/tests/public_site_stats_period.rs:638-720 | pass | Below-threshold state is withheld; the threshold fixture publishes five. |
| Define retention from a fixed trailing 30-day window, with the first seven days as cohort; count a return within the same window and withhold below five cohort members. | rust/src/db/repositories.rs:2749-2760,3545-3549; rust/tests/public_site_stats_period.rs:638-720 | pass | The threshold fixture checks cohort 6, retained 5, 83.3 percent. |
| Preserve a disclosure boundary with no member identifier, email, credential, or per-member row in the public response. | plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md, decision 1-2; tests/tooling/test_public_stats_disclosure_family.py:57-107; docs/api-reference.md:267-275 | pass | The public page reports only aggregate values and the withheld reason. |

## 3. Production implementation evidence

rust/src/db/repositories.rs defines the fixed request-backed member query at line 2742 and the fixed 30-day retention query at line 2749; the materialization applies the five-member boundary at lines 3540-3549. rust/src/server/public_site.rs renders the count and retention values or their withheld states at lines 2480-2500. rust/tests/public_site_stats_period.rs:638-720 exercises below-threshold withholding and the threshold-crossing values. The API reference describes the shared-key exclusion and both windows at docs/api-reference.md:267-275; CHANGELOG.md:397-405 records the disclosure contract.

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
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
uv run pytest tests/tooling/test_public_stats_periods.py tests/tooling/test_public_stats_disclosure_family.py tests/tooling/test_public_stats_interaction.py tests/tooling/test_public_stats_windows.py -q --tb=short
```

### Results

- The period target passed 5 tests; the leaderboard target passed 5; the interaction target passed 9. The four focused tooling files passed 34 tests. No failures or skips occurred in these focused runs.
- The shared evidence brief at /tmp/m043-closure-evidence.md reported the earlier workspace suite at 1776 passed and 0 failed with the tooling suite at 427 passed and 2 skipped. Those earlier figures are superseded: this closure session ran the full cargo matrix and the tooling suite itself, and the results are recorded above.
- That brief lists uv sync --locked but does not state its individual result; it was not run in this session.
- The brief also reports a local live capture with all eight periods returning 200 and refused period tokens returning 400. This session did not rerun the server or browser capture.

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` reported no diff.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` reported no diagnostic.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings` reported no diagnostic.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features` reported no diagnostic.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1` ran the full serial workspace suite and reported 1,780 tests with 0 failures and 2 ignored across 117 test binaries.
- `uv run ruff format --check scripts/ tests/tooling/` reported no formatting diff.
- `uv run ruff check scripts/ tests/tooling/` reported that all checks passed.
- `uv run pyright scripts/` reported 0 errors, 0 warnings, and 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` reported 429 passed and 1 skipped.
- `uv run python scripts/validate_release_docs.py` reported `status: pass`.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| Member facts are aggregate-only; NULL user identities do not become a count of one. | PUBLIC_STATS_MEMBER_COUNT_SQL at rust/src/db/repositories.rs:2742-2748; query-column allowlist in tests/tooling/test_public_stats_disclosure_family.py:57-107. |
| No count below five is exposed; withheld is distinct from zero. | Threshold enforcement at rust/src/db/repositories.rs:3544,3549; output state at rust/src/server/public_site.rs:2482-2489; regression assertions at rust/tests/public_site_stats_period.rs:678-720. |
| Retention uses one fixed 30-day window and a first-seven-day cohort, never caller-selected state. | PUBLIC_STATS_WEEKLY_RETENTION_SQL at rust/src/db/repositories.rs:2749 onward; ADR-0032 decision 2; fixed-window tooling guard at tests/tooling/test_public_stats_disclosure_family.py:108-158. |
| No member id, email, credential, or per-member row reaches the public response. | The only public SQL queries naming user_id are the member count and retention queries, guarded at tests/tooling/test_public_stats_disclosure_family.py:57-107; API disclosure text at docs/api-reference.md:267-275. |

## 6. Failure and recovery review

The public read path is read-only. Insufficient traffic is represented as withheld with a privacy explanation, not zero or an error. The focused integration test checks below-five and at-threshold behavior at rust/tests/public_site_stats_period.rs:678-720. A failed projection follows the page's existing unavailable/no-figures behavior; no partial durable state exists to reconcile. The fixed windows require no retry or recovery job.

## 7. Migration and compatibility review

No migration is required: the projections use the existing requests.started_at and requests.user_id columns. Existing public figures remain unchanged. The member count remains fixed at 24 hours, and retention remains fixed at 30 days; neither is widened by the selectable period control. The shared evidence brief reports the full serial workspace suite passed, but it was not rerun in this session.

## 8. Security review

The member count excludes NULL identities, and both member-derived outputs use a minimum denominator of five. The public SQL guard permits user_id only in the dedicated aggregate count and retention queries. No member identity, email, credential, or per-member row is projected. The public page states the withheld reason and does not expose a smaller count.

## 9. Documentation and operations

The API reference states the distinct-member count, shared-key exclusion, retention cohort and threshold at docs/api-reference.md:267-275. CHANGELOG.md:397-405 records the feature. The shared evidence brief reports release-document validation passed; it was not rerun in this session. No new operator command, scheduled job, setting, or operational recovery step is introduced.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| — | None specific to M036. | No unresolved M036 correctness or disclosure gap is supported by the reviewed code and focused tests. | No M036 corrective action. |

The earlier low-severity cache-isolation finding is closed by the corrective pass recorded in the commit list.

## 11. Roadmap disposition

Milestone closed; the next dependency may proceed. Both fixed request-backed disclosures have an explicit denominator, privacy boundary, tested withheld state, and public methodology.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready implementation plans table, with the status `implemented`; its row in the recently closed table; the public deployment subsystem row's closed range, which now reads M011-M043; the most-recently-closed summary line, which now names this milestone; and a dated registration paragraph for this milestone.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 036's body and its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/036-unique-users-and-weekly-retention.md`: the plan, whose status is `implemented`.
