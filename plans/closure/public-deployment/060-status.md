# Public Deployment Milestone 060 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/060-public-page-read-consolidation-and-validators.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-60--public-page-read-consolidation-and-conditional-responses`

Repository baseline reviewed: `4571f26b` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- None yet — the implementation and this record are uncommitted working-tree
  changes on top of `4571f26b`. The commit that carries them also carries the
  roadmap and registry rows.

## 1. Executive finding

Every visitor-independent public HTML page now composes its stored reads into
one SQLite gate acquisition per owner. `site_content` takes one acquisition
instead of three, and `published_models` takes one instead of three while
also carrying the page's bounded benchmark rows in that acquisition. A page
that combines both — the model directory, a model page, and the comparison
page — takes two acquisitions. Catalog `capabilities` and
`source_metadata` JSON is parsed only for the page-bounded row identifiers
the rendered document uses. Eligible public HTML carries a fresh strong
`ETag` and `Cache-Control: no-cache`; a matching `If-None-Match` returns
`304` before the body is rendered, with the public security headers and CSP
unchanged. Every input change alters the validator on the next request.
Neither `listed_plans` nor `public_rates` is cached: the pricing page reads
both projections fresh on every request and carries no validator, as do
statistics, discovery, registration, member, sign-in, and console surfaces.
The single SQLite gate, script-free surface, disclosure boundary, and every
rendered `200` body are unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `site_content` takes one acquisition instead of three | `rust/src/server/public_site.rs:1810`, `rust/src/public_site_content.rs:809`, `rust/src/public_site_content.rs:859`, `rust/src/public_site_content.rs:976`, `rust/tests/public_site_models.rs:819`, `tests/tooling/test_public_page_validators.py:135` | pass | One `Database` call composes the state, fixed page set, and operator markdown summaries; each piece keeps its own fallback and warning. |
| `published_models` takes one acquisition instead of three | `rust/src/server/public_site.rs:1122`, `rust/src/public_offering.rs:303`, `rust/src/catalog/reads.rs:16`, `rust/src/public_site_content.rs:1304`, `rust/src/public_stats.rs:1317`, `rust/tests/public_site_models.rs:847`, `tests/tooling/test_public_page_validators.py:135` | pass | One acquisition reads the operator declaration and servable projection, durable catalog rows, active tariff rates, and the page's bounded benchmark rows; each owner keeps its statement. |
| A page combining shell and published set takes at most two acquisitions | `rust/tests/public_site_models.rs:847`, `rust/tests/public_site_models.rs:868`, `rust/tests/public_site_models.rs:891` | pass | Directory, model page, and comparison page each assert two acquisitions. The pricing page does not call `published_models`; its three fresh acquisitions are recorded in Section 10. |
| Catalog JSON is parsed only for rows the page reads | `rust/src/server/public_site.rs:1092`, `rust/src/server/public_site.rs:1237`, `rust/src/server/public_site.rs:5664`, `rust/src/server/public_site.rs:5712`, `tests/tooling/test_public_page_validators.py:135` | pass | Directory parses published rows, the sitemap parses none, a model page parses only its published row, and the comparison parses only the resolved pair. |
| Eligible public HTML answers `304` on a matching fresh validator before rendering and keeps security headers and CSP | `rust/src/server/public_site.rs:5259`, `rust/src/server/public_site.rs:5281`, `rust/src/server/public_site.rs:5295`, `rust/tests/public_site.rs:2492`, `rust/tests/public_site.rs:2664`, `rust/tests/public_site.rs:2679`, `tests/tooling/test_public_page_validators.py:170`, `tests/tooling/test_public_page_validators.py:209` | pass | The conditional response takes a lazy body closure, checks `If-None-Match` first, and renders only for a full answer; a `304` carries no body and keeps the public security headers and `Cache-Control: no-cache`. Weak, listed, and wildcard matches are covered at `rust/tests/public_site.rs:2526`. |
| Every input change alters the validator on the next request immediately | `rust/tests/public_site_models.rs:943`, `rust/tests/public_site_models.rs:972`, `rust/tests/public_site_models.rs:1005`, `rust/tests/public_site_models.rs:1033`, `rust/tests/public_site.rs:2552`, `rust/tests/public_site.rs:2579`, `rust/tests/public_site.rs:2612`, `rust/tests/public_site.rs:2645`, `rust/tests/public_site.rs:2664`, `rust/tests/public_site.rs:2679` | pass | Offering, catalog, tariff, comparison pair, stored state, fixed page, appearance, generation configuration, documentation, and operator page changes are covered. No TTL exists. |
| Neither pricing projection is cached; both are read fresh per request | `rust/tests/public_site_models.rs:917`, `tests/tooling/test_public_page_validators.py:98`, `tests/tooling/test_public_page_validators.py:108`, `architecture/deep-dive-dashboard.md:207`, `docs/deployment.md:610` | pass | Pricing answers three acquisitions (shell plus fresh `listed_plans` and fresh `public_rates`); a tariff edit is live on the next request. |
| Excluded surfaces carry no validator or shared cache header | `rust/tests/public_site.rs:2707`, `rust/tests/public_site.rs:2739`, `tests/tooling/test_public_page_validators.py:181`, `tests/tooling/test_public_page_validators.py:192` | pass | Covers statistics, pricing, robots, sitemap, registration, console, sign-in, member, and asset/console source surfaces. |
| Forbidden-cache guard fails on deliberate revert and passes on the change | `tests/tooling/test_public_page_validators.py:108`, Section 4 | pass | In a temporary copy outside the repository, adding a `LazyLock` to `public_site.rs` made the guard fail with its exact forbidden-cache assertion while the unmodified copy passed all seven guard tests; the workspace was not altered. |
| No public body, figure, route, CSP, theme, or disclosure boundary changes | Section 4 focused targets and full serial suite; Section 9 | pass | Existing public-surface tests pass unchanged; the lazy rendering change and validator headers preserve rendered bytes and security headers. |
| Full verification matrix and documentation | Section 4; Section 9 | pass | Default and no-default checks, strict Clippy, serial suite, tooling suite, and documentation updates are recorded below. |

## 3. Production implementation evidence

- Owner-held connection-level readers let the handlers compose reads without
  moving SQL ownership: `rust/src/public_site_content.rs:809`,
  `rust/src/public_site_content.rs:859`, `rust/src/public_site_content.rs:976`,
  and `rust/src/public_site_content.rs:1304`; `rust/src/public_offering.rs:86`
  and `rust/src/public_offering.rs:303`; `rust/src/catalog/reads.rs:16`;
  and `rust/src/public_stats.rs:1260` with
  `rust/src/public_stats.rs:1317`.
- `site_content` at `rust/src/server/public_site.rs:1810` composes the
  stored state, fixed page set, and operator markdown summaries inside one
  `Database::call`; an acquisition-level failure maps each piece to its own
  existing fallback and warning.
- `published_models` at `rust/src/server/public_site.rs:1122` composes the
  declaration, catalog rows, active rates, and the page's benchmark rows in
  one acquisition. `PublishedRead` at `rust/src/server/public_site.rs:1006`
  names the page-bounded request; `read_published_benchmarks` at
  `rust/src/server/public_site.rs:1046` keeps benchmark reads inside the
  published-set acquisition; `PublishedPage` at
  `rust/src/server/public_site.rs:1029` returns the facts and benchmark rows
  from that same read.
- On-demand parsing: `catalog_rows_to_parse` at
  `rust/src/server/public_site.rs:1092` returns all published ids for the
  directory, none for the sitemap, only the model's own id for a model page,
  and only the resolved pair for comparison. `parse_published_facts` at
  `rust/src/server/public_site.rs:1237` parses `capabilities` and
  `source_metadata` only for those ids; unit tests at
  `rust/src/server/public_site.rs:5664` and
  `rust/src/server/public_site.rs:5712` pin the bounded scope and
  page-bounded parsing.
- Fresh conditional responses: `PUBLIC_REVALIDATION_CACHE_CONTROL` at
  `rust/src/server/public_site.rs:5250`, `conditional_public_html_response`
  at `rust/src/server/public_site.rs:5259`, `insert_validator` at
  `rust/src/server/public_site.rs:5281`, and `if_none_match_matches` at
  `rust/src/server/public_site.rs:5295`. The eligible handlers
  (`site_landing` `rust/src/server/public_site.rs:98`, `site_models`
  `rust/src/server/public_site.rs:323`, `site_model`
  `rust/src/server/public_site.rs:374`, `site_model_compare`
  `rust/src/server/public_site.rs:460`, `site_docs_index`
  `rust/src/server/public_site.rs:624`, `documentation_page`
  `rust/src/server/public_site.rs:704`, `informational_page`
  `rust/src/server/public_site.rs:2099`, and `site_markdown_page`
  `rust/src/server/public_site.rs:2146`) compute the validator from their
  fresh inputs before handing a rendering closure to
  `conditional_public_html_response`; a matching validator therefore returns
  `304` without assembling the HTML body.
- `site_pricing` at `rust/src/server/public_site.rs:543` remains
  unconditional and reads `listed_plans` and `public_rates` fresh on every
  request. No process-local cache of either projection and no new stored state
  was added.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

All required checks passed on the final working tree:

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` — exit 0.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings` — exit 0.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1` — exit 0; 128 test-binary result lines, 2,080 passed, 0 failed, 2 ignored (the pre-existing `dashboard_ttft_qualification` manual 10k/100k run and the Ollama-dependent `embeddings_api` test).
- `uv run ruff format --check scripts/ tests/tooling/` — exit 0; 118 files already formatted.
- `uv run ruff check scripts/ tests/tooling/` — exit 0; all checks passed.
- `uv run pyright scripts/` — exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` — exit 0; 586 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py` — exit 0; `status: pass`, `docs_checked: 7`, version 0.8.3.
- `git diff --check` — exit 0; no whitespace errors.

Focused results from the final tree: `public_site` 74 passed, `public_site_models`
25 passed, `public_site_content` 17 passed, `public_site_model_pages` 1
passed, `public_offering` 8 passed, and `dashboard_public_model_page` 2
passed. The forbidden-cache mutation proof ran in a temporary copy outside the
repository: unmodified copy 7 passed; adding a `LazyLock` declaration to its
copy of `public_site.rs` failed `test_no_process_local_cache_holds_a_pricing_projection`
with `1 failed, 6 passed`.

## 5. Invariant review

- Public HTML stays server-rendered and script-free under the public content
  security policy; no client program, third-party asset, web font, palette
  colour, or CSP relaxation was added. The `200` and `304` answers carry the
  same public security headers (`rust/src/server/public_site.rs:5259`,
  `rust/tests/public_site.rs:2492`).
- Every absolute public URL still comes from `[registration].base_url`
  through `ServerState::public_origin()`; no reflected `Host` header is used.
- Neither `listed_plans` nor `public_rates` is cached, precomputed, or
  reused across requests; offers and prices are read per request
  (`rust/tests/public_site_models.rs:917`,
  `tests/tooling/test_public_page_validators.py:108`).
- No public figure, disclosure boundary, page vocabulary, route set, or
  publication gate changed; `local` still mounts none of the public site.
- Public statistics period rules, single-flight cache, and read budget are
  untouched, and the comparison pair remains the only caller-controlled page
  input for its validator.
- Session-bearing, CSRF-bearing, member, console, registration, pricing,
  statistics, discovery, and asset responses carry no fresh shared validator
  or shared cache header
  (`rust/tests/public_site.rs:2707`, `rust/tests/public_site.rs:2739`).
- The single SQLite gate, `current_thread` runtime, streaming bridge, and
  routing selection lock are unchanged; no new process-local cache of a
  prohibited projection exists (`tests/tooling/test_public_page_validators.py:108`).

## 6. Failure and recovery review

- A read failure keeps each page's existing fallback or error behavior: a
  failed stored state read falls back to generation branding, a failed fixed
  page list to embedded defaults, a failed operator-page read to no operator
  pages, and a failed published dependency keeps the public-site-unavailable
  response; a failed benchmark read keeps the page's empty-row fallback.
- One failed stored piece does not change another piece's rendering rule; the
  acquisition returns each owner result separately and each is mapped to its
  own existing fallback and warning.
- Requests coalesce nothing across requests: there is no shared mutable cache
  to race, poison, or warm. A cancelled request drops its read result and
  parsed rows with no cleanup required.
- Restart loses nothing because no new persistent state, migration, or
  configuration leaf exists.
- Contention: each render holds the one gate for one short read per owner
  instead of three or more; no lock is held across HTML rendering, parsing, or
  an await, and a matching conditional request renders no HTML body.
- A malformed `If-None-Match` value is ignored rather than accepted, so it
  cannot force a stale `304`; weak, listed, and wildcard matching is bounded
  and tested (`rust/tests/public_site.rs:2526`).

## 7. Migration and compatibility review

No schema migration, stored value, configuration leaf, reload key, route
change, or `200` body change. Eligible public HTML responses gain `ETag` and
`Cache-Control: no-cache` and may answer `304` to a conditional request; all
other response headers and bodies keep their current rules. `local` behavior,
the public statistics cache and period rules, and member/console surfaces are
unchanged. The pricing page continues to serve its full fresh body without a
validator.

## 8. Security review

The public HTML content security policy, `nosniff`, referrer policy, and frame
options are unchanged and applied to both `200` and `304` answers
(`rust/src/server/public_site.rs:5259`, `rust/tests/public_site.rs:2492`).
Validators are digests of the exact fresh public inputs and carry no session,
CSRF, credential, or operator-private data; session-bearing, registration,
sign-in, member, console, pricing, and statistics responses are excluded
(`tests/tooling/test_public_page_validators.py:181`,
`tests/tooling/test_public_page_validators.py:192`). No new script, asset,
external origin, query parameter, or client-controlled input was added;
comparison pair remains decoded and never reflected. Diagnostics and logs did
not change; no secret enters the new response headers.

## 9. Documentation and operations

- `architecture/deep-dive-dashboard.md:207` states the one-acquisition bounds,
  page-bounded catalog parsing and benchmark folding, the fresh validator rule,
  the no-projection-cache rule, and the excluded response matrix.
- `docs/deployment.md:610` describes the public HTML `ETag` and
  `Cache-Control: no-cache` behavior, the `304` security headers, operator
  and tariff edit visibility, and the excluded surfaces.
- `plans/registry.md` and `plans/subsystems/public-deployment-roadmap.md`
  record closure.
- No operator configuration leaf, CLI command, diagnostic key, or recovery
  instruction changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The pricing page still takes three gate acquisitions (the shell plus fresh `listed_plans` and fresh `public_rates`), because the baseline pricing handler never called `published_models` and the binding no-projection-cache rule forbids caching either projection. | The pricing page pays one extra short acquisition per anonymous request; it remains bounded and unconditional with fresh offers and rates. The two-acquisition acceptance bound is met by the directory, model, and comparison pages that combine the shell with `published_models`. | None for this milestone; if pricing traffic becomes material, compose the two fresh owner reads inside one acquisition without caching either projection. |
| low | No sustained large-catalog latency or parse-time measurement was run for the new bounded reads or the lazy-render `304` path. | Correctness and bounded scope are proven by counters, structural guards, and deterministic tests, but no throughput or wall-clock improvement figure is claimed. | Measure only if a future capacity decision needs the figure. |

## 11. Roadmap disposition

Milestone closed; no next dependency is blocked by it. Public pages now meet
the one-acquisition owner bounds and on-demand parsing rule, revalidate fresh
visitor-independent HTML with `304`, and keep pricing projections uncached.

## 12. Registry updates

`plans/registry.md` Public deployment rows and the
`plans/subsystems/public-deployment-roadmap.md` milestone table mark M060
closed and point at this record. No closed milestone disposition or accepted
ADR was changed.
