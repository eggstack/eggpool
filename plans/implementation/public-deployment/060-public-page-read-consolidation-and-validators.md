# Public Deployment Milestone 60 — Public page read consolidation and conditional responses

Status: implemented

Repository baseline: `595db2e4` (branch `feat/routing-exposure-provider-family-correction`), schema head v86. The only working-tree change at baseline is the pre-existing dirty submodule `artifacts/eggpool-eggfetch-030`, which this milestone neither stages nor touches.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-60--public-page-read-consolidation-and-conditional-responses`
- `plans/subsystems/public-deployment-roadmap.md#4-current-state`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — the public disclosure boundary (invariants 13–14) and response truthfulness.
- `plans/000-long-term-specification.md#5-performance-posture` — structural runtime changes remain evidence-gated; blocking one shared gate is a capacity fact.
- `plans/000-long-term-specification.md#6-non-goals` — no multi-node or replacement storage architecture.

Applicable ADRs:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` — public site content, fixed page vocabulary, disclosure boundary (unchanged).
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` — public information experience and content security policy (unchanged).
- `plans/adrs/ADR-0024-public-statistics-window-and-granularity.md` — statistics windows and granularity (unchanged; the stats cache and budget are untouched).
- `plans/adrs/ADR-0028-interactive-public-statistics-without-script.md` — the statistics interaction stays script-free (unchanged).
- `plans/adrs/ADR-0032-public-disclosure-boundary-for-model-facts.md` — the disclosure boundary for model facts (unchanged).
- The repository rule in `AGENTS.md` under "The public pricing page publishes an offer and rates" is binding: neither the `listed_plans` projection nor the `public_rates` projection may be cached. This plan does not cache either projection.

Primary class: polish

## 1. Objective

Every public page render takes bounded SQLite gate acquisitions instead of six or
more, stops parsing the whole catalog's JSON on every request when the page does not
use it, and lets a revalidating client receive `304 Not Modified` for
visitor-independent public HTML whose inputs are unchanged — while every public byte,
figure, disclosure boundary, and security header stays the same and neither pricing
projection is cached.

## 2. Why this milestone is ready

No hard dependency. The public page handlers and their read owners exist, the
database exposes a single-acquisition read seam
(`Database::call_with_read_kind` / `Database::call`), and the
public statistics cache already demonstrates a bounded single-flight cache pattern
this milestone deliberately does not copy for pricing. Public-site content, model
pages, and comparison pages are closed milestones (`public-deployment`
M047–M059), and the architecture's disclosure and script-free rules are accepted
ADRs.

## 3. Current implementation evidence

- `site_content` in `rust/src/server/public_site.rs:1248-1290` makes
  three separate database acquisitions per public page:
  `read_state(&state.database)` (`:1250`,
  `rust/src/public_site_content.rs:805`), `read_pages(&state.database)`
  (`:1261`, `public_site_content.rs:847`), and
  `read_markdown_page_summaries(&state.database)` (`:1280`,
  `public_site_content.rs:957`). Every public page and the member shell call
  `site_content` (`server/public_site.rs:95,155,311,350,416,478,544,596,644,665`;
  `server/member_surface.rs:98,128`).
- `published_models` in `rust/src/server/public_site.rs:825-900` makes
  three more acquisitions: `public_offering::read_published` (`:833`),
  `CatalogRepository::list_models` (`:859`), and
  `public_site_content::public_rates` (`:865`). It then
  `serde_json::from_str` parses every catalog row's `capabilities` and
  `source_metadata` (`:875-882`) on every request even when the page
  reads only a subset. Directory, model, comparison, and pricing handlers call it
  (`:325,384,431,665`).
- All of those reads share the one SQLite gate
  (`rust/src/db/connection.rs:467`), so anonymous page traffic serializes
  with inference publication and finalization.
- Public HTML responses in `rust/src/server/public_site.rs` carry no
  `ETag`, `If-None-Match` handling, or `Cache-Control`
  validator. Only static assets and discovery artefacts set cache headers (around
  `:1118,1193`).
- The public statistics page already has a 60-second single-flight cache and a
  per-IP read budget (`rust/src/public_stats.rs:54-70`); this milestone
  leaves both untouched.
- `public_rates` aggregates the highest tariff revision per model alone and is
  read per request; `AGENTS.md:179-188` forbids caching either
  `listed_plans` or `public_rates`. A validator derived fresh from
  the same request's values does not cache the projection: every request still reads
  the rates so an edit is live on the next request.

## 4. Invariants that must not regress

- Public HTML stays server-rendered and script-free under the public content
  security policy (`default-src 'none'`, `style-src 'unsafe-inline'`,
  `img-src 'self'`), with no client program, third-party asset, web font, or
  new palette colour.
- Every absolute public URL comes from `[registration].base_url` through
  `ServerState::public_origin()`, never a reflected `Host` header.
- Neither `listed_plans` nor `public_rates` is cached, precomputed,
  or reused across requests; offers and prices are read per request.
- No public figure, disclosure boundary, page vocabulary, route set, or publication
  gate changes; `local` mounts none of it.
- The public statistics period rules, single-flight cache, and read budget are
  unchanged; the comparison pair and statistics period remain the only
  caller-controlled inputs.
- Responses that carry per-session state, CSRF cookies or tokens, signed-in member
  data, or operator console data never receive shared validators or shared cache
  headers.
- The single SQLite gate, `current_thread` runtime, streaming bridge, and
  routing selection lock are unchanged; no new process-local cache of a prohibited
  projection is introduced.

## 5. Scope

### In scope

- One read acquisition for the stored public-site content pieces
  (`site_content`'s state, pages, and markdown summaries), with each owner
  keeping its own statement.
- One read acquisition for `published_models`'s database inputs (published
  offering, catalog rows, rates), and parsing of catalog-row JSON only for what the
  rendered page reads.
- Fresh validators (`ETag`, `If-None-Match`, `304`) and a
  revalidation-friendly `Cache-Control` policy on visitor-independent public
  content HTML, excluding any response carrying session/CSRF state and excluding any
  response that would require caching a pricing projection.

### Explicitly out of scope

- Caching `listed_plans` or `public_rates`, or adding a stored/stale
  projection cache for them.
- Adding an in-process read budget to public content pages; front-door rate limiting
  and connection limits remain operator-proxy concerns (ADR-0013 decision 6), and the
  statistics page keeps its existing budget.
- Changing any public figure, methodology sentence, chart, layout, or disclosure.
- Changing the public statistics cache or queries.
- Member, sign-in, registration, invitation, recovery, or console response caching.
- Changing the database gate, runtime flavor, storage topology, or adding an HTTP/2
  upstream profile.

## 6. Required production changes

- `site_content` composes the state, pages, and markdown-summary reads inside
  one `Database` acquisition. Owners keep their own SQL and decisions; each
  piece's existing failure fallback (generation branding snapshot, embedded page
  defaults, or no operator pages) behaves exactly as today when its read fails.
- `published_models` composes `read_published`, catalog
  `list_models`, and `public_rates` inside one `Database`
  acquisition, and parses `capabilities`/`source_metadata` only for
  rows the page reads rather than for every catalog row. No cross-request cache holds
  the offering, catalog, rates, or parsed projections.
- Public content handlers gain a fresh response validator and conditional request
  handling for visitor-independent public HTML: the validator is derived from the
  exact fresh inputs that determine the document (stored site content, theme and
  generation configuration, published offering, catalog facts, rates, policy facts,
  and the existing canonical query input such as comparison pair or statistics
  period). A matching `If-None-Match` returns `304` before HTML
  rendering; a changed input changes the validator immediately. Any response that
  embeds per-request tokens, CSRF material, or signed-in state is excluded and keeps
  no shared validator.
- Keep the existing security headers and content security policy on both full and
  `304` responses; do not add a script, asset, or palette role.

## 7. Ordered work packages

### Work package A — One acquisition for the public site shell

Intent: read the stored site content once per page render.

Required changes:

- Expose connection-level reader helpers in the owning modules (state, page list,
  markdown summaries) so `site_content` composes them in one
  `Database::call` without moving SQL ownership out of its module.
- Preserve each piece's fallback on failure and all warning behavior; no new
  cross-request cache is added.

Acceptance evidence: a test seam (existing test-support/qualification read counter)
shows `site_content` takes one acquisition instead of three; fallback and
rendering tests stay green.

### Work package B — One acquisition and on-demand parsing for published models

Intent: stop paying three acquisitions and a whole-catalog JSON parse per page.

Required changes:

- Compose `read_published`, `list_models`, and `public_rates`
  in one acquisition. Keep `public_rates` fresh per request and never
  cached.
- Parse catalog `capabilities` and `source_metadata` lazily for the
  rows the page reads (or expose lookup methods that parse on demand), preserving
  every rendered value and provenance.
- Keep the existing failure behavior when a dependency read fails.

Acceptance evidence: read-count test shows `published_models` takes one
acquisition instead of three; a catalog with many rows is not fully parsed for a page
that reads one row; all public model/directory/comparison/pricing tests are
byte-identical for `200` bodies.

### Work package C — Conditional responses for visitor-independent public HTML

Intent: let a client revalidate cheaply without stale content or a cached pricing
projection.

Required changes:

- Add fresh validator computation and `If-None-Match` handling for the
  eligible public content handlers (landing, documentation, models directory, model
  pages, comparison; interpretation of the pricing page is governed by the
  no-projection-cache rule and must keep reading both projections on every request).
- Emit a revalidation-friendly `Cache-Control` and `ETag` on those
  responses; return `304` with no body when the validator matches. Never
  attach validators or shared caching headers to registration, sign-in, recovery,
  invitation, member, or console responses.
- Prove that an operator site edit, appearance edit, offering change, catalog change,
  tariff/rate edit, or generation/config change changes the validator on the next
  request; no TTL or stale window may hide it.

Acceptance evidence: `ETag`/`If-None-Match``/`304`
tests for eligible and ineligible handlers, plus invalidation tests for each input
class above.

### Work package D — Guards, docs, and operation surface

Intent: keep the forbidden-cache and freshness rules enforced after the milestone.

Required changes:

- Extend a focused tooling or Rust guard so a future change cannot cache
  `listed_plans` or `public_rates`, and so public HTML handlers do
  not lose the validator coverage or attach validators to session-bearing responses.
- State the page-acquisition bound and the validator freshness rule in the owning
  architecture document and in `docs/deployment.md` where the front-proxy
  caching expectation is described. No secrets, page identifiers, or cache keys in
  diagnostics.

Acceptance evidence: the guard fails on a deliberate forbidden cache or missing
validator and passes on the implemented state; docs reviewed against the code.

## 8. Failure, cancellation, restart, contention semantics

- A public read failure keeps the page's existing fallback or error behavior; one
  failed piece does not change another piece's rendering rule.
- Requests coalesce nothing across requests: there is no shared mutable cache to
  race, poison, or warm. A canceled request drops its read result and parsed rows;
  no cleanup is required.
- Restart loses nothing because no new state is persisted. No migration or new
  table is introduced.
- Contention: each render holds the one gate for one short read instead of three or
  more; no lock is held across HTML rendering or parsing.

## 9. Compatibility and migration

No migration, schema change, configuration leaf, route change, or body change for a
`200` response. Eligible public responses gain `ETag` and
`Cache-Control` headers and may answer `304` to a conditional
request; all other response headers and bodies keep their current rules.
`local` behavior, the public statistics cache and period rules, and
member/console surfaces are unchanged.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_model_pages -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test dashboard_public_model_page -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_offering -- --test-threads=1`
- Focused tests for the acquisition count, on-demand parse, validator freshness, and
  excluded responses; tooling guards including `test_public_site_surface.py`,
  `test_public_pricing.py`, and `test_public_stats_cache_identity.py`.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
~~~

Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `architecture/deep-dive-public-site.md` (or the public-surface architecture
  section that owns these handlers) — state the one-acquisition bound, the fresh
  validator rule, and the no-projection-cache rule.
- `docs/deployment.md` — describe the public HTML caching/revalidation
  headers and confirm offers/prices are re-read on every request.
- `plans/subsystems/public-deployment-roadmap.md` — milestone table and any
  closure wording.

## 13. Acceptance criteria

- `site_content` takes one database acquisition instead of three;
  `published_models` takes one instead of three; a page combining both takes
  at most two.
- `published_models` parses JSON only for rows the rendered page reads; a
  large catalog does not cause a whole-catalog parse for a single-model page.
- Eligible public HTML returns `304` on a matching fresh validator and a
  `200` with identical body on a changed input or no conditional header;
  every input change alters the validator immediately.
- Neither pricing projection is cached; `listed_plans` and
  `public_rates` are still read per request.
- No public body, figure, route, CSP, theme, or disclosure boundary changes; member,
  sign-in, registration, invitation, and console responses carry no new validators.
- Default and `--no-default-features` checks, strict Clippy, the serial suite,
  and the tooling suite are green.

## 14. Stop conditions

Stop and report rather than improvise when:

- any proposed solution caches `listed_plans` or `public_rates` or
  makes an offer or price stale;
- a validator would need a TTL that hides an operator edit or a tariff change;
- consolidating a read would change a per-piece fallback, an error body, or a
  disclosure sentence;
- a change requires a script, third-party asset, web font, new palette colour, or
  CSP relaxation;
- a change requires touching the SQLite gate, runtime flavor, or adding an HTTP/2
  upstream profile.

## 15. Closure evidence required

- Acquisition-count test results for the consolidated reads.
- `304`/`ETag` invalidation tests and the excluded-handler matrix.
- The forbidden-cache guard failing on a deliberate revert and passing on the change.
- Focused public-surface targets and the full serial suite results.
- Documentation updates with references.

## 16. Handoff notes

The owners' read functions currently take `&Database` and open their own
acquisition; add connection-level helpers in each owner module rather than copying
SQL into `server/public_site.rs`. Do not hold any mutex or lock across an
await while composing reads. Every request must still read `listed_plans` /
`public_rates` fresh. Follow `--test-threads=1` and never stage the
dirty submodule. Keep closed public-surface tests and guards passing; do not edit
closed closure records.
