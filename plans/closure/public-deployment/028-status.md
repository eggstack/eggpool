# Public Deployment Milestone 028 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/028-precision-public-surface-and-operator-markdown-pages.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-28--the-precision-public-surface-and-operator-authored-markdown-pages`

Repository baseline reviewed: `6198e55c2e8ab444516759378ecbd44be4376b83` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `983b327a` — the M028 precision public surface and the operator-authored
  Markdown pages: the design system and its markup, the operator page store and
  its additive migration, the bounded public namespace, the console editor with
  its preview, the revised guards, and the documentation. The change set was
  created from `6198e55c` on branch
  `feat/routing-exposure-provider-family-correction` and it shares a worktree with the
  Routing Policy and Request Admission change sets, which are separate and
  untouched by this record. The untracked `artifacts/` tree and `mock.pid` are
  development artefacts and are not part of this change set.

## 1. Executive finding

The M028 public-surface pass is implemented and verified in both of its
halves.

The design half replaces the ornamental pixel register with a quiet,
token-driven precision system. The marquee ticker, the scanline overlay, the
grid wallpaper, the hard four-pixel offset shadow, and the pixel arrow and
beacon sprites are retired; the server-drawn brand mark survives as the one
pixel accent because it is the product's mark and the same-origin fallback
favicon. A panel is now a hairline, the raised tier is a soft, wide,
low-opacity shadow capped at four rendered rules per viewport, the display
scale is typographic, the body measure is seventeen pixels on a
sixty-eight-character line, and every animation remains inside the reduced
motion guard.

The capability half gives the operator a Markdown page store. The pages live
in their own table, `public_site_markdown_pages`, created by one additive
migration; a closed, code-owned Markdown subset renders them; an enabled page
is served unauthenticated at `/site/pages/{slug}` under the same three public
gates; and the console gains a pages section whose preview renders through the
same parser and the same renderer the public page uses, so an operator sees
exactly what a visitor will see before publishing.

Both ADRs are honoured rather than bent: ADR-0026's precision geometry is what
ships, and ADR-0027's separate store, closed subset, bounded namespace, and
code-owned documentation section are what ship. The tooling guards that
encoded the superseded pixel register were revised against ADR-0026 instead of
being deleted or ignored.

M028 is closed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The stylesheet carries no marquee, no scanline overlay, no grid wallpaper, no pixel arrow sprite, and no pixel beacon, while the brand mark remains a server-drawn pixel sprite. | `tests/tooling/test_public_site_design_language.py`; `rust/src/public_site.rs::SITE_CSS`; `rust/src/server/public_site.rs::chevron_sprite` | pass | The guard asserts the retired selectors are absent and the brand sprite is present; the markup and the stylesheet were cross-checked so no class used in markup is absent from the stylesheet. |
| A panel is separated by a hairline and not by a shadow; at most four raised rules render in one viewport. | `tests/tooling/test_public_site_appearance.py` (the precision design system guard) | pass | The hard offset-shadow token is gone from `rust/src/theme.rs::public_palette_css` and the raised-tier cap is asserted. |
| Every animation sits inside the reduced-motion guard, and the surface still runs no script and loads no third-party asset. | `tests/tooling/test_public_site_design_language.py`; `tests/tooling/test_public_site_appearance.py` | pass | The public content security policy is unchanged at `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`; the live capture returned no script reference. |
| The 44px target floor, the one-row scrolling navigation, the skip link, the focus ring, and the bounded table and chart scrollers hold at 320, 360, and 390, with zero document overflow. | `tests/tooling/test_public_mobile_legibility.py`; live capture over the DevTools Protocol | pass | The guard passes; the live measurement reported `innerWidth == clientWidth == scrollWidth` at 360, 390, 768, and 1440 CSS pixels on the landing page, the operator page, and the documentation index, so the document overflow is zero. |
| The operator pages live in `public_site_markdown_pages`; the eight fixed slugs, their `CHECK` constraint, and the six code-owned documentation topics are unchanged, and no migration creates a documentation table. | `rust/tests/public_site_markdown_pages.rs::migration_adds_only_the_markdown_store_and_preserves_fixed_tables`; `tests/tooling/test_public_site_markdown_pages.py::test_the_operator_pages_live_in_their_own_table`, `::test_the_operator_table_is_not_a_documentation_table`, `::test_the_slug_grammar_and_the_reserved_vocabulary_are_fixed` | pass | Migration v82 is additive; the fixed page table and its `CHECK` constraint are untouched, and no documentation table exists. |
| An enabled operator page is served unauthenticated under an operator-public profile; a disabled page is not; a closed profile serves none; an unknown slug answers not found; the malformed paths are not public paths. | `rust/tests/public_site.rs::an_enabled_operator_page_is_served_unauthenticated`, `::a_withdrawn_operator_page_is_not_served`, `::an_unknown_operator_page_answers_not_found`, `::a_malformed_operator_page_path_is_not_a_public_path`, `::a_closed_profile_serves_no_operator_page` | pass | The malformed-path test covers `/site/pages/`, `/site/pages/a/b`, and `/site/pages/Bad`. |
| A stored body renders through the closed tag set: raw HTML is escaped, a `javascript:` link renders with no `href`, a protocol-relative and a `data:` URL are refused, and an image URL must be same-origin. | `rust/src/public_site_markdown.rs` (32 unit tests); `rust/tests/public_site.rs::an_operator_page_body_carries_no_markup`; `tests/tooling/test_public_site_markdown_pages.py::test_the_markdown_renderer_is_closed` | pass | The renderer emits only the twenty-four closed tags; destinations are an allowlist, and a refused destination renders as its label text with no anchor. |
| The console write is administrator-fenced, session-CSRF-checked, audited in the same transaction, and the preview renders through the public renderer. | `rust/tests/on_prem_admin_ui.rs::the_public_page_editor_is_refused_without_a_session_and_to_a_member`, `::an_administrator_authors_a_public_page_and_the_preview_is_the_public_page`; `rust/tests/public_site_markdown_pages.rs::a_markdown_page_write_audits_the_actor_and_slug`, `::markdown_page_delete_is_audited_only_when_a_row_is_removed` | pass | The write and the delete audit rows are written in the same transaction as the change; the preview returns the public page under the public content security policy with no canonical link. |
| An enabled page appears in the footer and in the sitemap, and the sitemap is built from the stored rows. | `rust/tests/public_site.rs::an_enabled_operator_page_appears_in_the_footer_and_the_sitemap`, `::a_withdrawn_operator_page_leaves_the_footer_and_the_sitemap`; `tests/tooling/test_public_site_markdown_pages.py::test_the_sitemap_is_built_from_the_stored_rows` | pass | The live capture returned `/site/sitemap.xml` with the page listed. |
| An operator page never appears in the documentation index. | `rust/tests/public_site.rs::an_operator_page_never_appears_in_the_documentation_index`; `tests/tooling/test_public_site_markdown_pages.py::test_an_operator_page_never_enters_the_documentation_index` | pass | The documentation section stays code-owned; the page carries the navigation and the footer but not the documentation index. |
| No configuration leaf is added; `local` mounts no public route and reads no operator page. | `rust/src/config.rs` (untouched), `rust/tests/public_site.rs::a_closed_profile_serves_no_operator_page` | pass | No configuration leaf was added or changed; the migration census moved from v81 to v82 only. |
| The three public gates, the front door, the one declared origin, the disclosure boundary, and the operator-asset rules are unchanged. | `rust/src/server/middleware.rs::is_public_site_path`, `::is_public_front_door`; `rust/src/server/mod.rs::build_router`; `tests/tooling/test_registration_surface.py` | pass | The public path predicate gained exactly one bounded namespace rule; the namespace is excluded from the profile-blind unconditional-public list, and the registration path census still names exactly six registration paths. |
| The store is bounded, the read is bounded, and the navigation cap is applied. | `rust/tests/public_site_markdown_pages.rs::the_page_row_read_is_bounded_and_carries_no_body`, `::markdown_navigation_filters_orders_and_limits_pages`; `tests/tooling/test_public_site_markdown_pages.py::test_the_navigation_is_capped_and_the_read_is_bounded`, `::test_the_stored_bounds_match_the_schema` | pass | One bounded row query returns at most sixty-four rows without their bodies, one more query returns the requested body, and the surface applies the eight-page navigation cap. |

## 3. Production implementation evidence

### The precision design system

- `rust/src/public_site.rs::SITE_CSS` is rebuilt as a token-driven system: a
  spacing scale, a type scale, a radius scale, hairline rules, two elevation
  tiers, and a reading measure. The ornamental selectors are gone.
- `rust/src/theme.rs::public_palette_css` emits the precision geometry
  tokens and no longer emits the hard `--site-shadow: 4px 4px 0` offset
  shadow. The palette block still follows the stylesheet, so an operator's
  palette still wins over the embedded defaults, and the embedded defaults
  still match the code-owned public default palette.
- `rust/src/server/public_site.rs` renders the new register:
  `render_capabilities` replaces `render_ticker`,
  `chevron_sprite` replaces the pixel arrow sprite, the terminal bar
  becomes the `.site-terminal-*` surface, and the grid band becomes
  `.site-band`. The navigation, the footer, the request example, the
  pipeline, the pricing table, the statistics chart, and the documentation
  layout were re-authored mobile-first.

### The operator Markdown pages

- `rust/src/public_site_markdown.rs` is a new module owning a closed
  Markdown subset: headings, paragraphs, fenced code blocks, unordered and
  ordered lists, block quotes, horizontal rules, pipe tables, and the inline
  forms for bold, italic, code, links, images, autolinks, and hard line
  breaks. Raw HTML is escaped, the emitted tag list is closed at twenty-four
  entries, and a link destination is accepted only as an absolute `http` or
  `https` URL, a `mailto:` URL, a same-origin relative path, or a
  fragment; an image destination must be a same-origin relative path because
  the public policy is `img-src 'self'`. A body's first-level heading maps
  to `h2` so the page title stays the page's only `h1`.
- `rust/src/public_site_content.rs` owns the store: the slug grammar
  (lower-case kebab-case, at most sixty-four characters), the reserved
  vocabulary (the eight fixed pages plus `docs, pages, register, verify,
  recover, reset, invite, static, robots.txt, sitemap.xml`), the field
  bounds, the read-one and read-summaries reads, the audited write, and the
  audited delete.
- `rust/assets/db/migrations/0082_public_site_markdown_pages.sql` is one
  additive migration creating `public_site_markdown_pages` and its
  navigation index, with every field bounded in SQL and again in Rust. The
  checksums ledger and the runtime manifest carry the new entry.
- `rust/src/server/middleware.rs::is_public_markdown_page_path` adds one
  bounded namespace rule: the path begins with `/site/pages/`, the
  remainder is exactly one segment with no slash, and that segment matches the
  slug grammar.
- `rust/src/server/public_site.rs` serves the page, adds it to the
  navigation, the footer, and the sitemap, and keeps the canonical and social
  URLs on the one declared origin.
- `rust/src/server/dashboard/site.rs` and
  `rust/src/server/dashboard/render/site.rs` add the console pages
  section: a list with the flags and the public URL, a create form, an edit
  form at `/admin/site/pages/edit?slug=`, a delete action, and a
  server-rendered preview reached by a form action so no script is needed. The
  console navigation gains one entry, `("site-pages", "/admin/site/pages",
  "Public pages")`.

### Documentation

`architecture/overview.md` (route topology and the v1–v82 census),
`AGENTS.md` (the layout note and the v1–v82 census),
`plans/subsystems/persistence-roadmap.md` (the v1–v82 census),
`docs/api-reference.md`, `docs/deployment.md` ("Operator-authored
public pages"), and `CHANGELOG.md` (two unreleased entries) are updated.

## 4. Verification executed

### Commands run

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib public_site_markdown -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_markdown_pages -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
~~~

### Results

- `cargo fmt --all -- --check`: exit 0.
- Strict workspace Clippy, default features: exit 0.
- Workspace `cargo check --no-default-features`: exit 0.
- Strict workspace Clippy, `--no-default-features`: exit 0.
- Full serial workspace suite (`--workspace --all-targets -- --test-threads=1`): exit 0;
  110 test-result lines; 1716 passed, 0 failed, 2 ignored.
- Focused targets, all green: `--lib public_site_markdown` 32;
  `--test public_site` 63; `--test public_site_content` 17;
  `--test public_site_markdown_pages` 12; `--test build_manifest` 4;
  `--test database_compatibility` 15; `--test on_prem_admin_ui` 24.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0.
- `uv run ruff check scripts/ tests/tooling/`: exit 0.
- `uv run pyright scripts/`: exit 0.
- `uv run pytest tests/tooling/ -q --tb=short`: exit 0; 395 passed, 1 skipped in
  105.97 s.
- `uv run python scripts/validate_release_docs.py`: exit 0;
  `{"docs_checked": 7, "production_release": "published 0.8.3", "status": "pass", "version": "0.8.3"}`.
- The Rust suite and the tooling suite were never run concurrently; the
  tooling suite takes a large share of the time budget and the installer test
  times out when a cargo build runs beside it.

### 4a. Live capture evidence

A throwaway instance was started under `/tmp` only, with the
`public-invited` profile on `127.0.0.1:18443`, a local administrator,
and a placeholder credential that is a non-secret local value and is not part
of this change set. The instance was stopped after the capture.

- The console sign-in succeeded over HTTP with the origin and referer pair a
  browser sends; `/admin/site/pages` answered 200.
- A page was authored through the console form and answered with a redirect to
  the pages list.
- `/site/pages/migration-guide` answered 200 and carried the title as
  the only `h1` and the authored section headings as
  `<h2 id="migrating-to-eggpool">`, `<h2 id="install">`,
  `<h2 id="point-your-client-at-the-gateway">`, and
  `<h2 id="verify">`, together with the authored list, table, quote, and
  code block.
- `/site` answered 200 with two navigation references to the page, and
  `/site/sitemap.xml` answered 200 and listed `migration-guide`.
- The stored theme switch was exercised through `POST /admin/site/state`:
  `theme=Nord` changed the emitted `--site-page` from
  `#101213` to `#3e434f`, and an empty `theme=` restored
  `#101213`.
- Mobile measurement used a device-metrics override on a real browser engine
  over the DevTools Protocol. The reported widths satisfied
  `innerWidth == clientWidth == scrollWidth` at 360, 390, 768, and 1440
  CSS pixels on the landing page, the operator page, and the documentation
  index, so the document overflow is zero at each measured width.

### 4b. Re-verification after the bookkeeping change set

The closure record and the plan, roadmap, and registry status updates were
written after the matrix above, and the tooling suite, the Python lint checks,
and the release-document validator were re-run against the tree with the
bookkeeping change set in place. The result is recorded in the table below.
The Rust matrix above was not re-run because no Rust source, test, migration,
manifest, or fixture changed after it; the only later change to the tree is
this record's own results table, which no guard reads.

| Command | Result |
|---|---|
| `uv run pytest tests/tooling/ -q --tb=short` | exit 0; 395 passed, 1 skipped |
| `uv run python scripts/validate_release_docs.py` | exit 0; `{"docs_checked": 7, "production_release": "published 0.8.3", "python_reference": "historical external artifacts", "status": "pass", "targets": ["linux-aarch64","linux-x86_64","macos-arm64"], "version": "0.8.3"}` |
| `uv run ruff format --check scripts/ tests/tooling/` | exit 0 |
| `uv run ruff check scripts/ tests/tooling/` | exit 0 |
| `uv run pyright scripts/` | exit 0 |

## 5. Invariant review

- The three public gates stand. The router mounts the public route group only
  under an operator-public deployment profile, the profile-aware
  `is_public_site_path` returns before the access-state read, and the
  public namespace never entered the profile-blind
  `is_unconditionally_public` list.
- The front door is unchanged: the apex answers with the public site for a
  visitor and with the console for a signed-in operator, and `/` is mounted
  on exactly one branch.
- The public content security policy is unchanged:
  `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`. No public
  page carries a script, a font download, or a third-party asset.
- Stored content stays escaped at render. A stored body never carries markup,
  a script, an event handler, or a form; the renderer emits only its closed
  tag list and a validated destination.
- The disclosure boundary is unchanged: the statistics page publishes the same
  two fixed windows from the same two stores under the same per-peer read
  budget, and the landing page still reads no statistics.
- Operator assets stay untrusted: bare file names, an allowlisted media type, a
  512 KiB cap, and `nosniff` with `default-src 'none'`.
- One origin still supplies every absolute public URL: canonical, social,
  sitemap, and the documentation `{origin}` token, projected from
  `[registration].base_url` and never from a reflected `Host` header.
- The fixed page vocabulary stays at eight slugs with its `CHECK`
  constraint, and the documentation vocabulary stays at six code-owned topics
  with its seven exact paths.
- `local` mounts no public route, reads no operator page, and behaves
  identically.
- No configuration leaf was added and no existing configuration key changed.
- The console write path stays administrator-fenced, session-CSRF-checked, and
  audited in the same transaction as the change.

## 6. Failure and recovery review

- A write upserts by slug, so a repeated save is idempotent in shape. A
  delete of an unknown slug is a no-op that returns `false` and writes no
  audit row.
- A write that fails mid-transaction leaves no row and no audit row, because
  both are written in the same transaction.
- The Markdown parser is total: every input produces output, and an
  unrecognised construct renders as escaped text rather than failing the
  page. A body that exceeds its bound is refused at write time rather than at
  render time.
- The read model is bounded: one row query returns at most sixty-four rows
  without their bodies, and one more query returns the requested body. The
  eight-page navigation cap is applied to that bounded set in the surface, so
  the row set is read once and shared by the navigation, the footer, and the
  sitemap.
- The public render path holds no cancellation-sensitive state. Nothing here
  adds a writer, a second gate, or a state machine, so the existing single
  SQLite gate and the existing restart behaviour are unchanged.

## 7. Migration and compatibility review

- One additive migration, v82, creates `public_site_markdown_pages` and
  its navigation index. No existing table is rebuilt and no row is rewritten.
  The pinned migration census moved from v81 to v82 in
  `rust/src/db/migrations.rs`, `rust/tests/build_manifest.rs`, and
  `rust/tests/database_compatibility.rs`, and the checksums ledger and
  the runtime manifest carry the new entry.
- The fixed page table and its `CHECK` constraint are untouched, and no
  migration creates a documentation table.
- An instance upgraded from the previous release renders exactly the page it
  rendered before, because the new table starts empty and the fixed pages, the
  documentation section, and the front door are untouched.
- The public route set gains one namespaced route. A path under it that names
  no existing page answers the same not-found page as any other unknown path.
- The design change is presentational and bounded by the stylesheet, the
  palette tokens, and the public renderers. The shell, the status codes, and
  the response headers are unchanged.
- Rollback is the revert of the binary and the drop of the new table; the
  fixed pages and the documentation are unaffected either way.

## 8. Security review

- The operator namespace is gated exactly as the fixed pages are. It is
  mounted only under an operator-public profile, it is recognised by the
  profile-aware predicate before the access-state read, and it was not added
  to the profile-blind unconditional-public list.
- The namespace rule is bounded to one slug-shaped segment. A path with a
  second segment, a trailing slash, or a non-conforming segment is not a
  public path and is refused by the same gate as any other unauthenticated
  path.
- The console write is refused without a session and to a member; a valid
  write is administrator-fenced, session-CSRF-checked, and audited in the
  same transaction as the change. A refused write writes no row.
- The renderer refuses a destination that is not on its allowlist, so a
  stored body cannot introduce a `javascript:` link, a protocol-relative
  URL, a `data:` URL, or a foreign image. A refused destination renders
  as its label text with no anchor.
- The console preview returns the public page under the public content
  security policy, so the preview carries no script and no third-party asset.
- No credential, request body, or secret value was added to persistence,
  diagnostics, or logs. The capture instance's placeholder credential lived
  only under `/tmp` and is not part of this change set.
- The operator's stored appearance remains operator-stored state on the
  existing singleton, and every stored colour is still projected through the
  same readability derivation.

## 9. Documentation and operations

- `architecture/overview.md` names the operator namespace in the route
  topology and states the v1–v82 census.
- `AGENTS.md` names the new module in the layout and states the v1–v82
  census.
- `plans/subsystems/persistence-roadmap.md` states the v1–v82 census.
- `docs/api-reference.md` names the public namespace.
- `docs/deployment.md` gains "Operator-authored public pages": what an
  operator may publish, the reserved slugs, the bounds, the navigation cap, and
  that the documentation section stays code-owned.
- `CHANGELOG.md` gains two unreleased entries: the presentational change
  and the operator-page capability.
- `architecture/deep-dive-*.md` were not edited; the public surface is
  not described there in a way this change makes stale.

### 9a. Plan amendment recorded here

The implementation plan's section 8 storage paragraph was amended during
implementation to state the implemented read model: one bounded row query
without the bodies plus one query for the requested body, with the eight-page
navigation cap applied in the surface rather than in SQL. The amendment
changed no acceptance criterion, no invariant, and no scope boundary. It is
recorded here as a factual note about the plan that governed the work.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The mobile evidence is device-metrics emulation of a desktop browser engine over the DevTools Protocol, not a physical device. The in-app browser could not provide a phone-width viewport, and the headless command-line window cannot be driven below a five-hundred-pixel layout. | A rendering difference specific to a real mobile engine or a real handset is not excluded. | None for this milestone. A device pass on the operator's own handsets is optional evidence. |
| low | The capture screenshots live outside the repository, in a temporary directory, consistent with the repository's treatment of the earlier visual artefact trees. | The change set carries no before-and-after image, so the presentational change is evidenced by the guards and the live capture rather than by a committed image. | None. The screenshots are reproducible from the running instance. |
| low | The eight-page navigation cap is applied in the surface layer over a read bounded at sixty-four rows. | A page set larger than the cap is truncated in the navigation while the sitemap still lists every enabled page. | None. This is the implemented read model recorded in section 4a of the plan. |

No critical, high, or medium finding remains for M028.

## 11. Roadmap disposition

M028 is closed. The design system, the operator Markdown page store, the
bounded public namespace, the console editor with its preview, the revised
guards, and the documentation are implemented and verified against the
acceptance criteria. The next dependency may proceed.

## 12. Registry updates

The M028 implementation-plan status line is `implemented`. The public
deployment roadmap's milestone row 28 reads `closed` and points at
`plans/closure/public-deployment/028-status.md`. In
`plans/registry.md` the M028 row moves out of the active implementation-plan
table, which is empty again, and lands in two places: the plan index carries
it as `implemented` with its handoff note, and the recently closed table carries
its disposition and its evidence. The most-recently-closed line extends to
M028, the public deployment subsystem row records M028 as closed, and the M028
activation and closure paragraph records the direction, the two accepted ADRs,
and the closure. No closed milestone was reopened, and no other milestone
changed status.
