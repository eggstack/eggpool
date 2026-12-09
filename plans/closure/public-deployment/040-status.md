# Public Deployment Milestone 040 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/040-a-geographic-breakdown.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-40--a-geographic-breakdown`

Repository baseline reviewed: `22ba1a4c` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `b41c7498` — registered the deferred milestones as blocked.
- `585a089f` — accepted ADR-0031 through ADR-0034, including ADR-0032 geography rules.
- `3aeafff3` — activated the milestones and added roadmap dependencies and registry rows.
- `4558a1eb` — added migration v83, the bundled country index and provenance, and migration v84 latency counters.
- `c6ba71d0` — public statistics period machinery and disclosure projections.
- `9c4b8dd1` — corrected the persistence schema census through v84.
- `23810d21` — added tooling guards for periods, disclosure, model routes, and the histogram.
- `6371f876` — public surface, guards, documentation, and revised legacy expectations.
- `22ba1a4c` — the corrective pass: the M043 open-ended quantile is published as a lower bound rather than an upper bound, ADR-0035 qualifies ADR-0032 decision 3 and ADR-0034 decision 4, and the public statistics period cache is keyed by the database identity as well as the period, so a projection computed for one database is never served for another.

## 1. Executive finding

The public statistics page publishes country-level request shares from request-backed periods. Ingress resolves the peer address through the existing trusted-proxy rule, converts it to a country code using the bundled asset, and stores only that code. Countries with fewer than five requests are grouped as Other countries. Geography is intentionally unavailable for rollup-backed periods because those aggregates carry no country dimension.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Country-only source and country-level granularity; no raw address persisted | ADR-0032 decision 6; `rust/src/public_geo.rs`; migration `rust/assets/db/migrations/0083_request_client_country.sql` | pass | Country code only; no raw address column is added or written. |
| Forwarded address trusted only behind configured proxy; otherwise use socket peer | `rust/src/server/auth.rs::trusted_client_ip`; `rust/src/server/inference.rs::request_country`; `rust/tests/public_site_stats_period.rs` | pass | Uses the throttle’s trusted-proxy rule. |
| Countries below five requests grouped | `rust/src/public_stats.rs::project_geography_shares`; `rust/tests/public_site_stats_period.rs`; live capture evidence brief | pass | Below-five traffic is aggregated into Other countries; exactly five may be named. |
| Public read performs no network lookup and does not expose an address | `rust/src/public_geo.rs`; `rust/src/server/public_site.rs`; live statistics capture evidence | pass | The database-backed country projection is request-scoped and country-only. |
| Geography on rollup-backed periods | `rust/src/db/repositories.rs` request-backed query; `rust/src/server/public_site.rs` unavailable-period note | partial | Rollups have no country dimension; the page states when geography is unavailable. |

## 3. Production implementation evidence

The bundled IPv4/IPv6 country index is looked up at ingress. For operator-public inference, a forwarded address is considered only if the socket peer is in `security.trusted_proxies`; otherwise the socket address is used. Publication persists `client_country`, not the raw address. Public country shares group request rows and apply the five-request threshold. No external geo service or public-read network call is introduced.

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

Recorded results: fmt, default and no-default Clippy, no-default check, tooling format/lint, pyright, and release-doc validation passed; the serial workspace suite reported 1776 passed and 0 failed; tooling tests reported 427 passed and 2 skipped. The throwaway operator-public instance returned 200 for all eight periods; its 24-hour geography panel showed US, DE, JP, FR, GB and an Other countries row for two countries below five requests.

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

- Raw IP addresses are not persisted or published; only the derived country code is stored.
- Forwarded client IP is trusted only from a configured proxy; invalid or ambiguous forwarding falls back to the socket peer.
- Small-country suppression is fixed at fewer than five requests and applied in the projection.
- Geography does not read from aggregate rollups, widen caller-controlled windows, or make a network call.
- Existing public CSP, script-free rendering, fixed period vocabulary, model bound, and read behavior remain unchanged.

## 6. Failure and recovery review

An unknown or unresolvable peer address yields no guessed country; null legacy rows are represented as unknown by the request projection. The write adds a derived nullable value to the existing request row and does not create a second state to reconcile. Public reads write nothing. Failed reads retain the existing degraded-panel behavior.

## 7. Migration and compatibility review

Migration v83 additively adds nullable `requests.client_country`; existing migrations are unchanged and old rows remain null. The bundled asset and provenance are included with the runtime assets. Migration v84 supports latency histograms and is not a geography dependency. No public API compatibility surface was changed.

## 8. Security review

The request peer is processed under the established trust rule, and only a country code reaches persistence. Public reads use the local bundled lookup/projection and do not fetch network data. The public page does not expose addresses, accounts, credentials, members, or request identities. The five-request threshold bounds small-country disclosure.

## 9. Documentation and operations

`rust/assets/geo/PROVENANCE.md` records the source, CC0 license, format, and regeneration procedure. The asset is bundled, so no operator download or service endpoint is required. The public page states its country-level methodology and unavailable-period state.

## 10. Unresolved findings

No findings remain outstanding for M040. The request-backed-only geography
panel is an accepted period boundary and is explicitly unavailable on
rollup-backed periods; adding country to rollups remains a separate decision
and migration.

Amended by milestone 45 on 2026-12-09 for factual accuracy; this correction was made in commit `AMENDMENT-PENDING`.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Geography is available only for request-backed periods; rollups carry no country dimension. | The public panel is absent on rollup-backed periods, so a visitor cannot compare geography over those spans. | None required for M040: the implementation displays an explicit unavailable note; adding country to rollups requires a separate decision and migration. |
| low | The period-cache isolation finding was closed: entries carry database identity as well as period. | Two test databases in one process could receive each other's cached read. | Resolved by the corrective commit; `rust/tests/public_site_stats_period.rs::the_period_cache_separates_one_database_from_another` covers isolation. |

## 11. Roadmap disposition

Milestone 40 is closed; the next dependency may proceed. Country-level request geography is implemented with trusted ingress, country-only storage, and the five-request rule. Its request-backed-period limitation is explicit and does not block the accepted milestone.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready implementation plans table, with the status `implemented`; its row in the recently closed table; the public deployment subsystem row's closed range, which now reads M011-M043; the most-recently-closed summary line, which now names this milestone; and a dated registration paragraph for this milestone.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 040's body and its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/040-a-geographic-breakdown.md`: the plan, whose status is `implemented`.
