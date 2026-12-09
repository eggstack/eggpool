# Public Deployment Milestone 042 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/public-deployment/042-per-model-and-comparison-pages.md

Source subsystem roadmap:

- plans/subsystems/public-deployment-roadmap.md#milestone-42--per-model-and-comparison-pages

Repository baseline reviewed: `22ba1a4c` on feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- 23810d21 — guards for the bounded model routes and disclosure family.
- 6371f876 — landed the public model and comparison pages.
- 22ba1a4c — corrective pass: publishes open-tail quantiles as marked lower bounds, updates the documentation, and keys cached projections by database identity to separate databases.

## 1. Executive finding
Milestone 042 is closed. The bounded model route family, fixed comparison,
sitemap entries, declared-origin canonical, and closed-profile gate are
implemented and covered by router tests. A local rebuilt-instance capture
taken on 2026-12-09 showed the per-model page, comparison page, and refused
unknown-model page; it was not retained because `artifacts/` is a development
artefact. Retained router/served-markup assertions are cited in section 2.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Resolve only one-segment model IDs present in the published week and current catalog | rust/src/server/middleware.rs:449-453; rust/src/server/public_site.rs:290-329; rust/tests/public_site_model_pages.rs:254-319 | pass | Unknown identifiers receive uniform non-reflecting 404 responses. |
| Fix comparison pair server-side, not from query or fragment | rust/src/server/public_site.rs:340-380; rust/tests/public_site_model_pages.rs:284-317 | pass | Query-selected pair produces the same response as the fixed route. |
| Bound sitemap and canonical to published models and declared origin | rust/src/server/public_site.rs:641-724; rust/tests/public_site_model_pages.rs:337-369 | pass | Up to 25 model URLs plus the comparison; hostile Host header does not alter canonical origin. |
| Mount no model pages on a closed profile; preserve public vocabulary | rust/src/server/mod.rs:1504-1593; rust/tests/public_site_model_pages.rs:371-383; tests/tooling/test_public_model_pages.py | pass | The local-profile test expects 404 for both route shapes. |
| Verify markup from a rebuilt live instance | `rust/tests/public_site_model_pages.rs::model_pages_comparison_and_sitemap_obey_the_public_boundary`; `tests/tooling/test_public_model_pages.py`; local capture taken 2026-12-09, not retained because `artifacts/` is a development artefact | pass | Capture showed the glm-5.3-flash page with three windows, fixed-pair comparison with combined totals, and uniform “Not found” page for an unknown model. |

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 3. Production implementation evidence

The middleware admits one encoded model segment and the exact compare path, while the router mounts these handlers only on the operator-public branch. The handler resolves IDs against the published trailing-week model set and current catalog; the fixed comparison takes the first two eligible models. sitemap_paths caps model IDs at the public series limit, and PageIdentity uses the declared-origin path. See rust/src/server/middleware.rs:390-453, rust/src/server/mod.rs:1504-1593, rust/src/server/public_site.rs:290-380, 641-724.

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

A local rebuilt-instance capture taken on 2026-12-09 showed the
`glm-5.3-flash` per-model page with its three windows, the comparison page for
the fixed top two models with “Combined totals for the selected models,” and
the refused unknown-model page with the uniform “Not found” response. The
capture and screenshots were not retained because `artifacts/` is a development
artefact. Retained router/served-markup assertions are in
`rust/tests/public_site_model_pages.rs::model_pages_comparison_and_sitemap_obey_the_public_boundary`
and `tests/tooling/test_public_model_pages.py`.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 5. Invariant review

No query parameter chooses a comparison pair, no model outside the published set gains a page, and the profile-blind public-path predicate is not widened. The focused test checks hostile Host handling, uniform unknown responses, sitemap bounds, and local-profile 404s. See rust/tests/public_site_model_pages.rs:254-383 and tests/tooling/test_public_model_pages.py.

## 6. Failure and recovery review

Unknown or malformed model paths fail closed; unavailable statistics omit figures; empty model sets do not create an unbounded route family. This adds no persistence or retry/recovery path.

## 7. Migration and compatibility review

No migration, stored-page slug, or configuration leaf was added. The eight stored page slugs and six documentation topics remain the separate fixed vocabularies; the new route family is bounded by the existing 25-model week limit.

## 8. Security review

The public route gate is profile-aware; unknown model IDs are not reflected; canonical/social identity does not trust Host; public HTML retains the script-free policy and existing disclosure boundary.

## 9. Documentation and operations
The API reference documents the model routes (docs/api-reference.md:312-324), and CHANGELOG.md:436-443 records the feature. Rebuilt-instance served markup and captures for the per-model, comparison, and refused unknown-model pages are recorded in section 4. No operator procedure or recovery command is added.

## 10. Unresolved findings

No findings remain outstanding for M042; the evidence-record gap is corrected
in this pass.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The record previously omitted evidence of the per-model page, comparison page, and refused unknown-model response. | Router tests established response behavior, but the record lacked a live capture description. | Corrected here: a local capture taken 2026-12-09 showed the three pages; it was not retained because `artifacts/` is a development artefact. Retained markup assertions are in `rust/tests/public_site_model_pages.rs::model_pages_comparison_and_sitemap_obey_the_public_boundary`. |

## 11. Roadmap disposition
Milestone 042 closes. The bounded routes, fixed comparison, sitemap and
canonical behavior, and closed-profile gate meet the milestone requirements.
A local capture taken on 2026-12-09 showed the per-model, comparison, and
refused unknown-model pages; it was not retained because `artifacts/` is a
development artefact. Retained assertions are cited in section 2. Roadmap row
42 reads `closed`, and the implementation plan status is `implemented`.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

## 12. Registry updates
Applied in the same commit as this record:

- `plans/registry.md`: the M042 dependency-ready implementation-plans row, with the status `implemented`; its recently closed row; the public-deployment subsystem row's closed range, which now reads M011-M043; the most-recently-closed summary sentence naming the per-model and comparison pages and their bounded route behavior; and a registration paragraph dated 2026-12-09 for M042.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 42's body and its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/042-per-model-and-comparison-pages.md`: the plan, whose status is `implemented`.
