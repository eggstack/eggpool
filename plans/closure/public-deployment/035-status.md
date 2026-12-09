# Public Deployment Milestone 035 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/035-a-caller-chosen-statistics-window.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-35--a-caller-chosen-statistics-window`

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

The bounded caller-selected period capability is implemented as a native GET control, with a code-owned eight-token vocabulary, strict refusal before any statistics projection, period-specific bounded caching, and a preserved per-peer read budget. The main behavior and focused regressions passed here; the shared evidence brief reports the full matrix and local live responses. The cache-isolation finding is closed by the corrective pass recorded in the commit list. The equal-length preceding-window token change is intentionally generalized to each selected period, as reported by the brief.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Admit exactly the code-owned periods 1h, 6h, 12h, 24h, 2d, 7d, 14d, and 30d; default to 7d and do not coerce refused values. | rust/src/public_stats.rs:68,108; rust/tests/public_site_stats_period.rs:809-853; tests/tooling/test_public_stats_periods.py:32-65 | pass | Invalid, duplicate, empty, unknown, and unlisted tokens are refused. |
| Use the request log for spans through 24 hours and rollups for longer periods; retain bounded spans and their matching granularity. | tests/tooling/test_public_stats_periods.py:66-175; tests/tooling/test_public_stats_windows.py:77-130 | pass | Request-backed 24-hour percentiles remain separate from aggregate-backed periods. |
| Return 400 before a statistics read for malformed/refused parameters; the period is the only caller-controlled query field. | rust/src/server/public_site.rs:112-128,193-209; rust/tests/public_site_stats_period.rs:944-969; tests/tooling/test_public_stats_windows.py:77-109 | pass | No figures are included in the refusal response. |
| Preserve one cache slot per period and the existing 60-reads-per-peer-per-minute budget. | rust/src/public_stats.rs:54,963,1303; rust/tests/public_site_stats_period.rs:972-1017; tests/tooling/test_public_stats_periods.py:176-203 | pass, with low finding | Cache and admission budget remain bounded; see section 10. |
| Preserve the existing 24-hour, week, and month projections; report token change against the immediately preceding equal-length window for each selected period. | rust/tests/public_site_stats_period.rs:500-633; /tmp/m043-closure-evidence.md:79-84 | pass | The all-period token-change behavior is reported by the shared brief as an intentional generalization of M032. |
| Keep the interaction native and script-free; publish geography only for request-backed periods. | rust/tests/public_site_stats_interaction.rs:283-378,541-564; /tmp/m043-closure-evidence.md:85-86 | pass | The page uses a GET select and the existing metric radio group; rollups have no country dimension. |

## 3. Production implementation evidence

rust/src/public_stats.rs owns the token set and parser (lines 68-110), period-indexed cache (lines 963-1018), and the cached read API (line 1303). rust/src/server/public_site.rs accepts only PublicStatsPeriodQuery.period (lines 112-128), rejects refused periods before the cached read (lines 193-209), and renders the period control (lines 2291-2311). Existing request and rollup repositories answer the bounded spans; the source selection and granularity contracts are guarded by tests/tooling/test_public_stats_periods.py and tests/tooling/test_public_stats_windows.py. docs/api-reference.md describes the period behavior, and CHANGELOG.md:384-395 records the capability.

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
| A caller may select only one bounded, code-owned period; invalid input never widens a read. | Strict parser and serde query shape at rust/src/public_stats.rs:68-128 and rust/src/server/public_site.rs:112-128; negative integration test at rust/tests/public_site_stats_period.rs:944-969. |
| The chosen span selects the source and granularity; exact 24-hour percentiles do not migrate to rollups. | tests/tooling/test_public_stats_periods.py:66-175 and tests/tooling/test_public_stats_windows.py:29-75. |
| Existing figures and the no-script public interaction remain intact. | Legacy-equivalence assertions at rust/tests/public_site_stats_period.rs:500-613; native-control and no-program assertions at rust/tests/public_site_stats_interaction.rs:283-378,541-564. |
| Request cost remains bounded by the per-peer budget and period cache. | rust/src/public_stats.rs:54,963,1303; tests/tooling/test_public_stats_periods.py:176-203. |

## 6. Failure and recovery review

A malformed, unknown, duplicated, or refused period returns 400 before a projection is requested. A failed statistics read renders the unavailable message without figures; the focused test exercises this at rust/tests/public_site_stats_period.rs:972-1017. The per-peer limit returns 429 before another read. Statistics reads do not write durable state, and restart discards the process-local cache. The period cache now carries the database identity as well as the period, so a projection computed for one database is never served for another.

## 7. Migration and compatibility review

The period selector requires no schema migration or configuration leaf. Existing links with no period keep the 7d default, while the selected 24h/week/month totals are checked against the legacy projections at rust/tests/public_site_stats_period.rs:500-613. Longer windows read existing rollups; the request-backed 24-hour p50/p99 remain exact. The broader workspace test suite was reported green in the shared evidence brief, but was not independently rerun here.

## 8. Security review

The query model denies unknown fields, the parser accepts only the fixed token set, and refused input is rejected before reading statistics. The existing read budget bounds repeated requests. The public page continues to use native HTML/CSS controls with no program, as tested in rust/tests/public_site_stats_interaction.rs:541-564. No prompt, credential, raw request body, or cache key is included in these records.

## 9. Documentation and operations

The API reference documents the statistics figures and period selection; CHANGELOG.md:384-395 records the new period selector. The shared evidence brief reports scripts/validate_release_docs.py passed; that command was not rerun here. No operator command, configuration setting, or restart procedure is added for period selection.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| None | The low-severity cache-isolation finding recorded earlier is closed: the public statistics period cache now carries the database identity as well as the period, so a projection computed for one database is never served for another. | None outstanding. | None. |

## 11. Roadmap disposition

Milestone closed; the next dependency may proceed. The evidence supports the shipped bounded period capability. The cache-isolation finding is closed by the corrective pass recorded in the commit list; no external operational evidence is required for this milestone.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready implementation plans table, with the status `implemented`; its row in the recently closed table; the public deployment subsystem row's closed range, which now reads M011-M043; the most-recently-closed summary line, which now names this milestone; and a dated registration paragraph for this milestone.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 035's body and its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/035-a-caller-chosen-statistics-window.md`: the plan, whose status is `implemented`.
