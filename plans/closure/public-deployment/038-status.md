# Public Deployment Milestone 038 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/038-market-share-by-model-author.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-38--market-share-by-model-author`

Repository baseline reviewed: `22ba1a4c` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `b41c7498` — registered the deferred milestones as blocked.
- `585a089f` — accepted ADR-0031 through ADR-0034, including ADR-0032 author attribution.
- `3aeafff3` — activated the milestones and added roadmap dependencies and registry rows.
- `4558a1eb` — storage and asset groundwork, including migrations v83/v84 and the bundled country index.
- `c6ba71d0` — public statistics period machinery and disclosure projections.
- `9c4b8dd1` — corrected the persistence schema census through v84.
- `23810d21` — added tooling guards for periods, disclosure, model routes, and the histogram.
- `6371f876` — public surface, guards, documentation, and revised legacy expectations.
- `22ba1a4c` — corrective pass: publishes open-tail quantiles as marked lower bounds, updates the documentation, and keys cached projections by database identity to separate databases.

## 1. Executive finding
Milestone 038 is closed. The operator-configured exact model-id to author map, the Unmapped models row, and the page statement that the mapping is operator-set are implemented, verified, and captured live. Authorship is not inferred from model names, providers, or catalogue metadata, and the map remains live-reloadable. Section 4 records the served seven- and thirty-day author-share rows and their capture files.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One operator-owned mapping per exact model id; no inference | ADR-0032 decision 4; `rust/src/config.rs::PublicStatsConfig::author_for_model`; `rust/src/public_stats.rs::project_author_shares`; `rust/tests/public_site_stats_period.rs` | pass | Mapping is config-only and applied in projection. |
| Unmapped models remain together in one Unmapped models row; shares use the same window | `rust/src/public_stats.rs`; `rust/tests/public_site_stats_period.rs`; `rust/tests/public_site_stats_leaderboard.rs` | pass | Author share includes unmapped traffic; no catalogue or provider inference. |
| Mapping changes take effect on live reload | `rust/src/config_reload_policy.rs` field disposition and `public_stats_author_mapping_classifies_as_live` test | pass | `public_stats.model_authors` is classified Live. |
| Public page names the authority and defines the share | `rust/tests/public_site_stats_leaderboard.rs::the_page_states_how_its_figures_are_collected`; `docs/api-reference.md` | pass | Integration test asserts the methodology copy; API docs state operator authority. |
| Author row, unmapped treatment, and authority visually captured on rebuilt instance | `artifacts/m035-visual/pages/site-stats-period-7d-opentail.html`; `artifacts/m035-visual/pages/site-stats-period-30d-opentail.html`; desktop, phone, and tall captures listed in section 4 | pass | Captures show mapped author shares, Unmapped models, and the operator-set explanation. |

## 3. Production implementation evidence

The new `[public_stats].model_authors` map is operator-owned configuration. Exact-key lookup supplies the author; absent entries remain unmapped. Projection combines traffic by author without storing authorship in the catalogue or database. The public statistics page publishes the share and states that the mapping is operator-set. No migration or stored-state table was added.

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

The seven-day served page is `artifacts/m035-visual/pages/site-stats-period-7d-opentail.html` and its tall capture is `artifacts/m035-visual/tall/opentail-7d-1440-tall.png`. The author-share panel publishes UNMAPPED MODELS 67 (14.3%), MOONSHOT AI 114 (24.3%), and ZHIHU AI 288 (61.4%).
The thirty-day page is `artifacts/m035-visual/pages/site-stats-period-30d-opentail.html`; desktop and phone shots are `artifacts/m035-visual/shots/opentail-30d-1440.png` and `artifacts/m035-visual/shots/opentail-30d-390.png`, with tall captures `artifacts/m035-visual/tall/opentail-30d-1440-tall.png` and `artifacts/m035-visual/tall/opentail-30d-390-tall.png`. Its author-share panel publishes UNMAPPED MODELS 154 (15.0%), MOONSHOT AI 246 (23.9%), and ZHIHU AI 630 (61.2%). The served page states the mapping is operator-set.

## 5. Invariant review

- A model resolves by exact configured id to at most one author; no author is inferred from an id, provider, or catalogue metadata.
- Unmapped traffic is not dropped or assigned; it remains in the single unmapped share.
- The share uses the selected window and existing projection; no account, credential, cost, request identity, or member is exposed.
- The model bound, fixed period set, public CSP, server-rendered markup, and script-free surface remain unchanged.

## 6. Failure and recovery review

The mapping is immutable request input from the loaded config; the public read does not write state. Missing mappings resolve to the unmapped row rather than a partial inferred value. Invalid map leaves are rejected by config validation. A live config transition is classified explicitly; no persistence, retry, or restart reconciliation was introduced.

## 7. Migration and compatibility review
No migration, stored state, or catalogue schema change was added. The new configuration is live-reloadable (`public_stats.model_authors`); old configurations default to an empty map and therefore publish unmapped traffic. Cache entries now include database identity (`database.config().path`), and an entry from another database is treated as a miss. The new regression test `the_period_cache_separates_one_database_from_another` covers this isolation; it is production-neutral because one process serves one database.

## 8. Security review

Author names are operator-supplied display labels and are validated for empty/trimmed/control-character constraints. They are confined to the public statistics surface; no credentials or internal model-routing dimensions are used. Public access and the existing content security policy are unchanged.

## 9. Documentation and operations

`docs/api-reference.md` records that the mapping is operator-set and never inferred. The public surface methodology states its authority and window. No database or asset maintenance step is required; operator changes use normal config reload.

## 10. Unresolved findings
| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The rebuilt-instance capture of the author-share panel, Unmapped models row, and operator-set explanation was previously absent from the record. | The browser-visible presentation for this disclosure lacked direct evidence. | None remains. `artifacts/m035-visual/pages/site-stats-period-7d-opentail.html` and `artifacts/m035-visual/pages/site-stats-period-30d-opentail.html`, with their desktop/phone/tall captures listed in section 4, show the published author-share rows and operator-set explanation. |
| low | The process-local period and statistics caches were keyed by period rather than database identity. | Two test databases in one process could receive each other's cached read. | None remains. The corrective commit keys every entry by `database.config().path`, treats another database's entry as a miss, and adds `the_period_cache_separates_one_database_from_another`; this is production-neutral because one process serves one database. |

## 11. Roadmap disposition
Milestone 038 closes: the operator-configured author map, Unmapped models row, and operator-set explanation are implemented, verified, and captured live. The seven- and thirty-day author-share rows are present in the named rebuilt-instance captures. Roadmap row 38 reads `closed`, and the implementation plan status is `implemented`.

## 12. Registry updates
Applied in the same commit as this record:

- `plans/registry.md`: the M038 dependency-ready implementation-plans row, with the status `implemented`; its recently closed row; the public-deployment subsystem row's closed range, which now reads M011-M043; the most-recently-closed summary sentence naming the operator-configured author-share panel with its Unmapped models row; and a registration paragraph dated 2026-12-09 for M038.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 38's body and its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/038-market-share-by-model-author.md`: the plan, whose status is `implemented`.
