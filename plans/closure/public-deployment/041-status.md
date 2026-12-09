# Public Deployment Milestone 041 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/public-deployment/041-benchmark-scores.md

Source subsystem roadmap:

- plans/subsystems/public-deployment-roadmap.md#milestone-41--benchmark-scores

Repository baseline reviewed: 22ba1a4c on feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- 4558a1eb — storage and asset groundwork for the deferred milestones.
- c6ba71d0 — public statistics period machinery and disclosure projections.
- 23810d21 — guards for disclosure, model routes, and histogram behavior.
- 6371f876 — landed the public deployment capabilities reviewed here.
- `22ba1a4c` — the corrective pass: the M043 open-ended quantile is published as a lower bound rather than an upper bound, ADR-0035 qualifies ADR-0032 decision 3 and ADR-0034 decision 4, and the public statistics period cache is keyed by the database identity as well as the period, so a projection computed for one database is never served for another.

## 1. Executive finding

M041 is closed. Third-party benchmark rows are projected from cached model metadata into a separate panel, with score, source, observation time/age, hidden-source behavior, and empty states. The supplied evidence brief reports live captures with scores for two models and a hidden-source state for a third.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Attribute third-party scores and show observation age separately from instance traffic | ADR-0032 decision 7; rust/src/server/public_site.rs:2728-2776; docs/api-reference.md:293-298 | pass | The scores have their own panel and source/observed columns. |
| Hide configured/stored sources and show an empty state for absent metadata | rust/src/public_stats.rs:1178-1312; rust/tests/public_site_benchmarks.rs:153-194 | pass | Both hide controls and the no-score state are covered. |
| Keep the metadata read bounded and parameterized; do not publish private facts | rust/src/public_stats.rs:43-47, 1178-1220; rust/tests/public_site_benchmarks.rs:78-151, 196-224 | pass | Oversized lists fail closed; sentinel account, credential, cost, error, request, and member fields are absent from the projection. |
| Do not fetch on the public read path or alter the instance's own traffic figures | rust/src/public_stats.rs:1178-1312; rust/src/server/public_site.rs:265-275, 2285-2307; local captures taken 2026-12-09, not retained because the `artifacts/` tree is a development artefact | pass | The projection reads the local metadata store; scores remain outside traffic totals. |

## 3. Production implementation evidence

The accepted disclosure rule is `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md:195-204`.
public_benchmarks reads model_info_overrides and
model_info_canonical.detail_json for at most 25 requested model IDs, using
bound parameters; hidden sources are excluded before metadata is projected.
The renderer escapes benchmark text and displays the source and observed age in
the separate Benchmark scores panel. See `rust/src/public_stats.rs:1178-1312`
and `rust/src/server/public_site.rs:2728-2776`.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv sync --locked
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

### Results

The supplied brief reported the earlier workspace suite at 1,776 tests with 0 failures and the tooling suite at 427 tests with 2 skipped. Those earlier figures are superseded: this closure session ran the full cargo matrix and the tooling suite itself, and the results are recorded below.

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

Third-party claims remain attributed and are not labeled as this instance's
measurement; they do not enter traffic aggregates. Operator hide flags suppress
scores, the data remains cached/local, and no unbounded model list reaches the
metadata queries. Evidence: `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md:195-204`;
`rust/tests/public_site_benchmarks.rs:78-224`.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 6. Failure and recovery review

Missing, malformed, future-dated, or incomplete benchmark fields produce no published row; hidden sources produce no scores. Query failure defaults to an empty projection rather than exposing raw metadata. No new durable state or recovery step was introduced. See rust/src/public_stats.rs:1053-1220.

## 7. Migration and compatibility review

No migration or new configuration leaf is needed; the projection reuses the cached metadata and existing hide override. The existing traffic windows and model rows remain unchanged.

## 8. Security review

Reads are capped at 25 model IDs and use SQL placeholders. The focused test plants private sentinel values and verifies they are not projected. Assumption: the accepted ADR-0032 policy governs source eligibility; this closure does not claim a new per-vendor legal review.

## 9. Documentation and operations

The API reference and changelog describe attributed benchmark publication (docs/api-reference.md:293-298; CHANGELOG.md:429-435). No new operator command or recovery procedure is introduced.

## 10. Unresolved findings

No findings remain outstanding for M041.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The period-cache isolation finding was closed: entries carry database identity as well as period. | Two test databases in one process could receive each other's cached read. | Resolved by the corrective commit; `rust/tests/public_site_stats_period.rs::the_period_cache_separates_one_database_from_another` covers isolation. |

## 11. Roadmap disposition

Milestone 41 is closed; the next dependency may proceed. The cache-isolation finding is closed by the corrective pass recorded in the commit list; no external operational evidence is required for this milestone.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready implementation plans table, with the status `implemented`; its row in the recently closed table; the public deployment subsystem row's closed range, which now reads M011-M043; the most-recently-closed summary line, which now names this milestone; and a dated registration paragraph for this milestone.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 041's body and its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/041-benchmark-scores.md`: the plan, whose status is `implemented`.
