# Public Deployment Milestone 039 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/039-cost-per-session.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-39--cost-per-session`

Repository baseline reviewed: `22ba1a4c` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `b41c7498` — registered the deferred milestones as blocked.
- `585a089f` — accepted ADR-0031 through ADR-0034, including ADR-0032 refusal of cost per session.
- `3aeafff3` — activated the milestones and added roadmap dependencies and registry rows.
- `4558a1eb` — storage and asset groundwork, including migrations v83/v84 and the bundled country index.
- `c6ba71d0` — public statistics period machinery and disclosure projections.
- `9c4b8dd1` — corrected the persistence schema census through v84.
- `23810d21` — added tooling guards for periods, disclosure, model routes, and the histogram.
- `6371f876` — public surface, guards, documentation, and revised legacy expectations.
- `22ba1a4c` — the corrective pass: the M043 open-ended quantile is published as a lower bound rather than an upper bound, ADR-0035 qualifies ADR-0032 decision 3 and ADR-0034 decision 4, and the public statistics period cache is keyed by the database identity as well as the period, so a projection computed for one database is never served for another.

## 1. Executive finding

M039 is closed by the complete and intentional refusal in ADR-0032 decision 5: no cost-per-session figure is published. This milestone does not define a session, currency, unit, suppression threshold, or rounding rule because no such figure is admitted. Cost remains an operator commercial fact outside the public statistics projection.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Resolve whether cost per session is publishable | ADR-0032 decision 5; `plans/implementation/public-deployment/039-cost-per-session.md` | pass | Decision refuses publication and closes the item by refusal. |
| No cost-per-session value or cost column reaches public projection/markup | `rust/src/public_stats.rs` forbidden-column boundary; public stats tests and tooling disclosure-family guard | pass | No cost-per-session projection or panel was added. |
| No session, currency, unit, or rounding semantics are invented | ADR-0032 decision 5; implementation and public markup | pass | Those choices are expressly undecided because nothing is published. |
| Existing public figures and public-site boundary remain intact | full serial workspace suite; live statistics capture results in evidence brief | pass | All listed statistics routes and periods responded as recorded. |

## 3. Production implementation evidence

No cost-per-session feature was implemented. The completed production outcome is refusal: no query, stored field, config leaf, API figure, or public panel computes cost per session. Existing cost columns remain outside the disclosure projection. The reference page’s session-cost figure is not reproduced.

## 4. Verification executed

The following results are recorded in the supplied M035–M043 evidence brief; they were not rerun while authoring this closure record.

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

Recorded results: fmt, default and no-default Clippy, no-default check, tooling format/lint, pyright, and release-doc validation passed; the serial workspace suite reported 1776 passed and 0 failed; tooling tests reported 427 passed and 2 skipped. No cost-specific runtime figure or browser capture is applicable to the refused capability.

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

- Operator commercial cost remains outside the public statistics disclosure boundary.
- No cost figure becomes a price, quote, charge, settlement input, tariff, or admission decision.
- No inference session boundary, currency, unit, or rounding semantics are implied.
- Existing fixed-window figures, script-free rendering, CSP, and read behavior are unchanged.

## 6. Failure and recovery review

There is no new cost read, write, or partial state to recover. Public reads remain read-only. Existing budget and settlement state is untouched; no billing path is changed.

## 7. Migration and compatibility review

No migration, configuration leaf, or stored state was added. The existing forbidden-column policy remains in force. No compatibility or rollback change is introduced.

## 8. Security review

The refusal prevents disclosure of operator commercial cost and member spend. No member, account, credential, or settlement detail is projected. Existing public authentication and response security policy are unchanged.

## 9. Documentation and operations

ADR-0032 records the refusal and explicitly leaves session boundary, currency, unit, suppression, and rounding undecided. No operator setup or recovery procedure is needed for an unpublished figure.

## 10. Unresolved findings

No findings remain outstanding for M039.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The period-cache isolation finding was closed: entries carry database identity as well as period. | Two test databases in one process could receive each other's cached read. | Resolved by the corrective commit; `rust/tests/public_site_stats_period.rs::the_period_cache_separates_one_database_from_another` covers isolation. |

## 11. Roadmap disposition

Milestone 39 is closed by the refusal decision; the next dependency may proceed. No cost metric is published, and no session or monetary semantics were decided.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready implementation plans table, with the status `implemented`; its row in the recently closed table; the public deployment subsystem row's closed range, which now reads M011-M043; the most-recently-closed summary line, which now names this milestone; and a dated registration paragraph for this milestone.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 039's body and its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/039-cost-per-session.md`: the plan, whose status is `implemented`.
