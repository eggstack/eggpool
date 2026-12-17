# Public deployment Milestone 028 — The precision public surface and operator-authored Markdown pages

Status: implemented

Repository baseline: `6198e55c2e8ab444516759378ecbd44be4376b83`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-28--the-precision-public-surface-and-operator-authored-markdown-pages`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13–14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
- `plans/adrs/ADR-0027-operators-may-publish-markdown-pages.md`

Primary class: capability

## 1. Objective

Two bounded outcomes in one coherent public-surface pass.

First, the public stylesheet and the public markup are rebuilt in a
precision-modern register: quiet surfaces, hairline rules, a typographic display
scale, two elevation tiers with a scarce raised tier, a mobile-first
composition, and the server-drawn brand mark kept as the single pixel accent.
The ornamental pixel register - the marquee ticker, the scanline overlay, the
grid wallpaper, the pixel arrow sprite, the pixel beacon - is retired.

Second, an operator can publish pages of their own in Markdown. A new store
holds the pages, a closed code-owned Markdown subset renders them, the pages are
served from a bounded namespace under the same three public gates, and the
console gains a pages section with a server-rendered preview.

## 2. Why this milestone is ready

Hard dependencies M005, M015, M017, M019, M020, M023, and M026 are closed, so
the public route group and its gate, the stored page vocabulary and its console
editor, the code-owned documentation section, the operator-settable appearance,
the code-owned palette and type system, the discovery metadata and the one
declared origin, and the mobile legibility work all exist and are proven.

ADR-0026 and ADR-0027 are accepted, so the design direction and the
operator-page boundary are settled and do not need a decision during
implementation.

## 3. Current implementation evidence

- `rust/src/public_site.rs` - the branding snapshot and `SITE_CSS`, the whole
  stylesheet constant, currently built for the pixel register.
- `rust/src/theme.rs` - `PublicPalette` (eleven roles),
  `PublicPaletteOverrides` (eight), `public_palette_css()`, which currently
  emits a hard `--site-shadow:4px 4px 0` offset shadow,
  `default_public_palette()`, and the readability derivation.
- `rust/src/server/public_site.rs` - every public handler and the HTML
  renderer: `render_shell`, `render_home`, `render_docs_index`,
  `render_docs_topic`, `render_plan_cards`, `render_rate_table`,
  `render_stats`, `build_stats_chart`, `render_footer`,
  `navigation_markup`, `render_sitemap`, `sitemap_paths`,
  `brand_sprite`, `pixel_sprite`, `arrow_sprite`, `render_ticker`,
  `render_spec_strip`, `render_pipeline`, `render_transparency`, and
  `render_home_cards`.
- `rust/src/server/middleware.rs` - `is_public_site_path`, the
  profile-aware predicate, and the `authenticate` early return.
- `rust/src/server/mod.rs` - the public route group mounted under the
  operator-public profile, the `/admin/site` console routes, and the front
  door.
- `rust/src/public_site_content.rs` - the stored-content module: the fixed
  `PAGE_SLUGS` vocabulary of eight slugs, the state and page stores, the
  validators, the audit-writing writes, and the plan and rate projections.
- `rust/src/public_site_docs.rs` - the code-owned six-topic documentation
  vocabulary and the `{origin}` token.
- `rust/src/server/dashboard/site.rs` and
  `rust/src/server/dashboard/render/site.rs` - the console editor handlers and
  the console editor page.
- `rust/assets/db/migrations/` - the append-only migration set, the
  `checksums.json` ledger, and the `rust/assets/runtime-manifest.json` entry
  that carries the ledger digest.
- `rust/tests/public_site.rs`, `rust/tests/public_site_content.rs`,
  `rust/tests/public_registration.rs`, `rust/tests/build_manifest.rs`,
  `rust/tests/database_compatibility.rs`.
- `tests/tooling/test_public_site_design_language.py`,
  `test_public_site_appearance.py`, `test_public_site_theme.py`,
  `test_public_site_surface.py`, `test_public_mobile_legibility.py`,
  `test_public_front_door.py` - the guards that encode the current register
  and the current route set.

## 4. Invariants that must not regress

- The three public gates stay: the router mounts the public routes only under
  an operator-public deployment profile, `is_public_site_path` returns early
  before the access-state read, and the public namespace never enters the
  profile-blind `is_unconditionally_public` list.
- The front door is unchanged: the apex answers with the public site for a
  visitor and the console for a signed-in operator, and `build_router` mounts
  `/` on exactly one branch.
- The public content security policy is unchanged:
  `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`. No public
  page carries a script, a font download, or a third-party asset.
- The stored content stays escaped at render. A stored body never carries
  markup, a script, an event handler, or a form.
- The disclosure boundary is unchanged: the statistics page publishes the same
  two fixed windows from the same two stores, with the same per-peer read
  budget, and the landing page still reads no statistics.
- Operator assets stay untrusted: bare file names, an allowlisted media type, a
  512 KiB cap, and `nosniff` with `default-src 'none'` on the response.
- One origin supplies every absolute public URL: canonical, social, sitemap,
  and the documentation `{origin}` token, projected from
  `[registration].base_url`, never from a reflected `Host` header.
- The fixed page vocabulary stays at eight slugs with its `CHECK` constraint,
  and the documentation vocabulary stays at six code-owned topics with its
  seven exact paths.
- `local` mounts no public route, reads no operator page, and behaves
  identically.
- No configuration leaf is added, and no existing configuration key changes.
- The console write path stays administrator-fenced, session-CSRF-checked, and
  audited in the same transaction as the change.

## 5. Scope

### In scope

- The public stylesheet in `rust/src/public_site.rs`, its tokens in
  `rust/src/theme.rs`, and the public markup in
  `rust/src/server/public_site.rs`.
- The operator Markdown page store, its additive migration, and its bounded
  public namespace.
- The console pages section and its preview.
- The tooling guards that encode the superseded register, revised against
  ADR-0026, and the guards that encode the route and vocabulary set, revised
  against ADR-0027.
- The architecture, deployment, and API documentation the change makes stale.

### Explicitly out of scope

- Per-page theming, custom templates, custom routes, embeds, and any
  file-upload surface.
- A visitor-facing theme toggle, a web font, a script, and a third-party asset.
- Any change to the statistics projection, the pricing projection, the plan
  store, the billing ledger, the admission split, or the request path.
- Any change to the console's own visual design; the console keeps its own
  theme system and stylesheet.
- A second public URL, a custom domain, and per-visitor content negotiation.
- The `local` profile's behaviour.

## 6. Required production changes

### Design system

The stylesheet becomes a token-driven precision system: a spacing scale, a
type scale, hairline rules, a radius scale, two elevation tiers, and a reading
measure. Surfaces are the three grounds the palette already defines. A panel is
a hairline with no shadow. A raised element uses a soft, wide, low-opacity
shadow, and at most four raised rules render in one viewport: the hero, the
request example, the filled primary action, and at most one band accent. The
display scale becomes typographic - a tight negative tracking, a fluid size
between a phone and a desktop, balanced wrapping, and no text shadow - and
body text sits at seventeen pixels on a sixty-eight character measure.

Motion stays CSS-only and stays entirely inside
`@media (prefers-reduced-motion: no-preference)`, and it becomes calm: a soft
hero entrance and a still caret. The stepped vocabulary is retired.

The ornamental elements are removed: the marquee ticker, the scanline overlay,
the grid wallpaper, the pixel arrow sprite, and the pixel beacon. The
capability list the ticker carried becomes a static, wrapped row. The
pipeline's arrows become ordinary SVG chevrons. The brand mark stays a
server-drawn pixel sprite with crisp edges.

The palette block stays declared after the stylesheet, so the operator's
palette still wins over the embedded defaults, and the embedded defaults still
match the code-owned public default palette.

### Markdown subset

A new module owns a closed, code-owned Markdown subset: headings, paragraphs,
fenced code blocks, unordered and ordered lists, block quotes, horizontal
rules, pipe tables, and the inline forms for bold, italic, code, links,
images, autolinks, and hard line breaks. Everything unrecognised is escaped
text, and raw HTML is never passed through.

The renderer emits a fixed list of tags and no operator-controlled attribute
beyond a validated URL and a generated heading id. A link URL is accepted only
as an absolute `http` or `https` URL, a `mailto:` URL, a same-origin
relative path, or a fragment; a refused URL renders as text with no anchor at
all. An image URL is accepted only as a same-origin relative path, because the
public policy is `img-src 'self'`.

### Storage

One additive migration creates `public_site_markdown_pages` with the slug,
title, summary, Markdown body, enabled flag, navigation flag, navigation
position, and the audit columns, every field bounded in SQL and again in Rust.
The body is bounded at twenty thousand characters. The eight stored pages, their
table, their `CHECK` constraint, and the `PAGE_SLUGS` constant are untouched.
No migration creates a documentation table.

The store exposes read-one, read-all, write, and delete, with a write and a
delete both audited in the same transaction as the change. The navigation is
not a second read: the same bounded row set serves the navigation, the footer,
and the sitemap, and the surface applies the navigation's eight-page cap to
it. A slug is a lower-case kebab-case token of at most sixty-four characters,
and the reserved slugs are refused.

### Public surface

The operator namespace is `/site/pages/{slug}`. The public path predicate
keeps naming the fixed pages and the documentation paths as exact literals and
gains one bounded rule: the path begins with `/site/pages/`, the remainder is
exactly one segment with no slash, and that segment matches the slug grammar.
A request for `/site/pages/`, `/site/pages/a/b`, or `/site/pages/Bad` is not
a public path and is refused by the same gate as any other unauthenticated
path.

A page is served when it is enabled. It appears in the public navigation only
when the operator asks for it, and the navigation lists at most eight operator
pages. It appears in the footer when it is enabled. An enabled page appears in
the sitemap, built from the stored rows rather than from a second list, and its
canonical and social URLs come from the same declared origin.

The documentation section stays code-owned. An operator page never appears in
the documentation index.

### Operator surface

The site editor gains a pages section: a list of the operator's pages with
their flags and their public URL, a create form, an edit form, a delete action,
and a server-rendered preview of the Markdown that is written before it is
published. The preview renders through the same parser and the same renderer
the public page uses.

## 7. Ordered work packages

### Work package A — The precision design system

Intent: replace the ornamental register with a quiet, token-driven system while
keeping every property that was doing real work.

Required changes: the stylesheet in `rust/src/public_site.rs` and the palette
tokens in `rust/src/theme.rs`, including the retirement of the hard offset
shadow token and the addition of the two elevation tiers and the radius scale.

Acceptance evidence: a tooling guard proves the absence of the marquee, the
scanline overlay, the grid wallpaper, and the pixel sprites other than the
brand mark; that the raised tier is capped; that a panel carries a hairline and
not a shadow; and that every animation sits inside the reduced-motion guard.

### Work package B — The public markup refresh

Intent: rebuild the landing, documentation, pricing, statistics, and about
surfaces in the new register, mobile-first.

Required changes: the renderers in `rust/src/server/public_site.rs`, the
navigation, the footer, the request example, the pipeline, and the capability
row that replaced the ticker.

Acceptance evidence: the existing public-site integration tests pass; the
mobile legibility guard still passes at its pinned widths; and a live capture
at a desktop width and at a phone width shows the new composition under the
default palette and under a bundled theme.

### Work package C — The operator page store and its migration

Intent: give the operator somewhere to put a Markdown page.

Required changes: the additive migration, its checksums entry, the runtime
manifest digest, the pinned migration counts, and the store API beside the
existing stored-content API.

Acceptance evidence: the migration compatibility target and the manifest
target pass; a store integration target proves the round trip, the reserved
slug refusal, the bounds, the audit rows, and the navigation limit.

### Work package D — The operator page namespace

Intent: serve an enabled operator page, and refuse everything else.

Required changes: the bounded predicate rule, the route, the handler, the
navigation, footer, and sitemap entries, and the canonical and social
metadata.

Acceptance evidence: a public-site integration test proves an enabled page is
served unauthenticated under an operator-public profile, a disabled page is
not, a closed profile serves none, an unknown slug answers not found, and the
malformed paths are not public paths.

### Work package E — The console editor

Intent: let the operator write, preview, and withdraw a page.

Required changes: the console handlers and the console editor page.

Acceptance evidence: a console integration test proves the write is refused
without a session token and from a non-administrator, that a valid write is
audited, that the preview renders the stored Markdown through the public
renderer, and that a delete removes the page and writes its audit row.

### Work package F — Tests, guards, and documentation

Intent: keep the repository's own evidence honest.

Required changes: the tooling guards that encoded the superseded register,
revised against ADR-0026; the guards that encoded the route and vocabulary
set, revised against ADR-0027; the architecture overview; and the deployment
and API documentation.

Acceptance evidence: the tooling suite passes in full, and the documentation
names the new namespace, the new store, and the new console surface.

## 8. Failure, cancellation, restart, contention semantics

The store writes are single-transaction and idempotent in shape: a write
upserts by slug, and a delete of an unknown slug is a no-op that returns
`false` and writes no audit row. A write that fails mid-transaction leaves no
row and no audit row, because both are in the same transaction.

A page read is a bounded query on the same path the site already reads its
stored content: one bounded row query returns the pages' facts without their
bodies, and one more returns the body of the page a visitor asked for. The
navigation's eight-page cap is applied to that bounded row set in the surface
rather than in SQL, so the row set is read once and shared by the navigation,
the footer, and the sitemap.

The public render path has no cancellation-sensitive state: a Markdown body is
parsed and rendered per request, and a malformed body renders as escaped text
rather than failing the page. The parser is total - every input produces
output - and a body that exceeds its bound is refused at write time rather
than at render time.

Nothing here adds a writer, a second gate, or a new state machine, so the
existing single SQLite gate and the existing restart behaviour are unchanged.

## 9. Compatibility and migration

One additive migration creates the operator table and its index. No existing
table is rebuilt, no row is rewritten, and no configuration key is added or
removed.

An instance upgraded from the previous release renders exactly the page it
rendered before, because the new table starts empty and the fixed pages, the
documentation section, and the front door are untouched. The public route set
gains one namespaced route; a path under it that names no existing page answers
the same not-found page as any other unknown path.

The design change is presentational and is bounded by the stylesheet, the
palette tokens, and the public renderers. The shell, the route set, the status
codes, and the response headers are unchanged.

The change is rolled back by reverting the binary and dropping the new table;
the fixed pages and the documentation are unaffected either way.

## 10. Required tests

Focused unit and integration targets, all run serially:

`@bash
cargo test --manifest-path rust/Cargo.toml --lib public_site_markdown -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_markdown_pages -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
`@

Required new coverage: the Markdown subset escapes raw HTML, refuses a
`javascript:` link, refuses a protocol-relative and a `data:` URL, emits no
tag outside its closed list, renders a heading with a unique id, renders a
fenced code block verbatim, and renders a pipe table with header cells; the
store proves the round trip, the slug grammar, the reserved slugs, the bounds,
the audit rows, and the navigation limit; the public surface proves the served
page, the refused page, the closed profile, the unknown slug, and the malformed
paths; the console proves the fence, the CSRF check, the audit, the preview,
and the delete.

Tooling guards: the revised design-language and appearance guards, a guard
that the operator pages live in their own table, that the fixed vocabulary and
its `CHECK` constraint are unchanged, that no migration creates a documentation
table, that the namespace rule is bounded to one segment, and that the sitemap
is built from the stored rows.

## 11. Required verification commands

`@bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
`@

Plus the narrowest focused target for each change, and the tooling suite:

`@bash
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
`@

## 12. Documentation updates

- `architecture/overview.md` - the public route topology gains the operator
  namespace, and the public-surface ownership note names the new store.
- `architecture/deep-dive-*.md` where the public surface is described.
- `docs/deployment.md` - the operator's new pages surface, and what an
  operator may publish.
- `docs/api-reference.md` - the public namespace, if the reference enumerates
  the public paths.
- `CHANGELOG.md` - the presentational change and the new capability.

## 13. Acceptance criteria

1. The public stylesheet carries no marquee, no scanline overlay, no grid
   wallpaper, no pixel arrow sprite, and no pixel beacon; the brand mark
   remains a server-drawn pixel sprite with crisp edges.
2. A panel is separated by a hairline and not by a shadow; at most four raised
   rules render in one viewport.
3. Every animation sits inside the reduced-motion guard, and the surface still
   runs no script and loads no third-party asset.
4. The 44px target floor, the one-row scrolling navigation, the skip link, the
   focus ring, and the bounded table and chart scrollers hold at 320, 360, and
   390, with zero document overflow.
5. The operator pages live in `public_site_markdown_pages`; the eight fixed
   slugs, their `CHECK` constraint, and the six code-owned documentation topics
   are unchanged, and no migration creates a documentation table.
6. An enabled operator page is served unauthenticated under an operator-public
   profile at `/site/pages/{slug}`; a disabled page is not; a closed profile
   serves none; an unknown slug answers not found; and the malformed paths are
   not public paths.
7. A stored body renders through the closed tag set: raw HTML is escaped, a
   `javascript:` link renders with no `href`, a protocol-relative and a
   `data:` URL are refused, and an image URL must be same-origin.
8. The console write is administrator-fenced, session-CSRF-checked, audited in
   the same transaction, and the preview renders through the public renderer.
9. An enabled page appears in the footer and in the sitemap, and the sitemap is
   built from the stored rows.
10. No configuration leaf is added; `local` mounts no public route and reads no
    operator page.

## 14. Stop conditions

Stop and report rather than improvise when: the palette projection would need a
second hand-written palette; the operator namespace would need a prefix rule
that makes every future `/site` route public; the Markdown subset would need
raw HTML or an operator-controlled class or style; the fixed page table would
need a wider `CHECK`; the documentation section would need to become
operator-owned; a tooling guard contradicts an accepted ADR rather than
encoding a superseded one; or the scope expands into the console's own visual
design, the statistics projection, or the request path.

## 15. Closure evidence required

The closure record must contain: the exact verification commands run with their
exit codes and pass/fail counts; the migration evidence that the new table is
additive and that the fixed vocabulary is untouched; the security evidence
that the three gates, the content security policy, and the escaping property
hold; the live capture evidence at a desktop width and at a phone width under
the default palette and under a bundled theme; an explicit statement of what
the milestone does not claim; and the registry and roadmap status updates.

## 16. Handoff notes

Rust tests must run serially. The tooling suite takes a large share of the
budget, so never run it beside a cargo build. `artifacts/` and `mock.pid` are
untracked development artefacts: stage paths explicitly and never stage
everything. The public surface renders without an instance running, so the
composition can be reviewed from the renderer; the statistics and pricing
surfaces need a seeded database. The brand mark stays a pixel sprite because it
is the product's mark and the fallback favicon, and that is the one exemption
from the register change.
