# Public Deployment Milestone 023 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/023-discovery-metadata-and-instance-aware-surface.md`

Source decision record:

- `plans/adrs/ADR-0025-discovery-artefacts-and-one-declared-origin.md`
  (accepted; extends ADR-0019 with the metadata a page needs to be
  describable, and changes no disclosure boundary)

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-23--discovery-metadata-discovery-artefacts-and-an-instance-aware-public-surface`

Repository baseline reviewed: `d2559775` on branch
`feat/routing-exposure-provider-family-correction`, plus the uncommitted M021,
M022, and M023 change sets on the working tree.

Implementation commits or pull requests:

- None. The work is uncommitted on the working tree at the baseline above. No
  commit was requested for these milestones.

## 1. Executive finding

The public surface had no identity a crawler or a link preview could use. A page
carried a title and, sometimes, an icon: no meta description, no canonical URL,
no social tags, no `robots.txt`, and no `sitemap.xml`. The code-owned
documentation went further and told every operator to call
`https://gateway.example.com` — a host that belongs to no instance.

Each page now states a meta description, and carries a canonical link plus the
Open Graph and Twitter tags that accompany it when the operator declared an
origin. `/site/robots.txt` and `/site/sitemap.xml` describe exactly what the
instance publishes, the documentation and the landing-page example name the
instance's own origin, and every page has a same-origin fallback icon.

**One origin, and no second leaf.** A canonical and a verification link must name
the same host, so both read `[registration].base_url` — the leaf that already
existed because a link must not be built from the caller-controlled `Host`
header. Reflecting that header would make an unauthenticated page a
cache-poisoning vector for any proxy in front of the instance, so it is never
read. The value is projected onto `ServerState::public_origin` once, with the
trailing slash removed and any whitespace or control character treated as
undeclared, rather than read per request in five places.

**A missing origin removes a tag rather than inventing one.** With no declared
origin a page states its description alone: no canonical, no social tags, no
sitemap — because a sitemap of relative URLs is invalid — and the documentation
keeps a visible `{origin}` token instead of a domain that belongs to nobody. That
is a real limitation, and ADR-0025 records it as the price of never publishing a
guessed origin.

**The sitemap cannot drift.** It is generated from `PAGE_SLUGS` filtered by the
same enabled flag the pages are served under, plus `topic_path` for the six
code-owned topics, so its set equals the mounted page set by construction rather
than by a second list someone has to remember to update.

**The policy did not widen.** The public content security policy is still
`img-src 'self'`, so the fallback icon is a same-origin route under a fixed
code-owned digest rather than an embedded data URI. An unedited instance gained a
page description and an icon without gaining any new source of anything.

## 2. Requirement-to-evidence matrix

| Exit condition | Evidence |
|---|---|
| A public page carries a meta description | `render_shell` emits it unconditionally from `PageIdentity::description`, which `summarize` guarantees non-empty by falling back to the title; `rust/tests/public_site.rs::a_public_page_describes_itself_from_the_one_declared_origin` and `::a_page_without_a_declared_origin_publishes_no_absolute_url` both assert it |
| A canonical and social tags appear only when an origin is declared | the head's tags are built inside `match page.path.zip(site.origin.as_deref())`, whose `None` arm returns two empty strings; both integration tests assert presence and absence, and `tests/tooling/test_discovery_metadata.py::test_every_absolute_tag_appears_only_where_an_origin_is_known` fails any tag emitted before the gate |
| `/site/robots.txt` and `/site/sitemap.xml` answer under an operator-public profile | `site_robots` and `site_sitemap` in `rust/src/server/public_site.rs`, mounted in `rust/src/server/mod.rs`; `::the_discovery_documents_name_only_what_the_instance_publishes` asserts both bodies |
| They are not mounted under `local` | both paths are absent from `is_unconditionally_public` and mounted only in the operator-public route group; `::a_closed_profile_serves_no_public_path` asserts `404` for the two documents and the fallback icon |
| The sitemap's set equals the mounted page set and its URLs are absolute | `sitemap_paths` reads `PAGE_SLUGS` and `topic_path`; the integration test asserts the exact fifteen absolute URLs in order and that the operator's off-origin legal documents are not listed |
| Documentation examples name the declared origin or no domain | `rust/src/public_site_docs.rs::with_origin` substitutes `DOC_ORIGIN_TOKEN`; the integration tests assert the origin in one instance and the token in the other; `::no_topic_names_a_host_of_its_own` and `::test_the_documentation_names_declared_origin_and_no_placeholder_domain` fail a literal host |
| Every page has a same-origin fallback icon under the unchanged policy | `FALLBACK_FAVICON_DIGEST` and `fallback_favicon`; `::the_fallback_icon_is_same_origin_and_carries_no_execution_context` asserts the body, the media type, `nosniff`, and the `404` for an unknown digest; the guard asserts `img-src 'self'` and the absence of `data:` |
| No request header reaches a published URL | the guard forbids `header::HOST`, `"host"`, and `HOST` in the surface module; the origin is `state.server.public_origin()` only |
| The full matrix is green | section 4 |

### Defects found during closure and fixed

1. **The effective page could not name its own route.** The first
   `PageIdentity::stored` used `page.slug`, which `EffectivePage` did not carry:
   the projection held a title, a subtitle, and a body. Guessing the route from
   the title would have been the wrong fix, so `EffectivePage` gained the slug it
   was already keyed by, and `default_page` and `effective_page` fill it. A
   canonical now reads the route from the copy rather than inferring one.
2. **The social tags were first emitted without an origin.** The draft built
   `og:title`, `og:description`, and `twitter:card` unconditionally and gated only
   the URL. ADR-0025 says a page without an origin emits the meta description
   alone, so the whole social block moved inside the origin match; the guard now
   fails a tag that appears before it.
3. **Strict Clippy rejected the collapsed `if` in a documentation test.** A
   nested `if let`/`if` became a `let`-`else` guard, which is the narrower fix.
4. **The registration guard's non-registration allowlist did not know the two
   new paths.** `tests/tooling/test_registration_surface.py` refuses a `/site`
   path that is neither a registration route nor a known page, which is exactly
   the discipline that keeps a new public path from being added silently. The two
   discovery documents joined that list rather than the assertion being loosened.

## 3. Production implementation evidence

| File | What it now owns |
|---|---|
| `rust/src/server/mod.rs` | `ServerState::public_origin` and its projection from `[registration].base_url`, the accessor, and the two route mounts |
| `rust/src/server/middleware.rs` | the two exact literals in `is_public_site_path` and their absence from `is_unconditionally_public` |
| `rust/src/server/public_site.rs` | `PageIdentity`, `summarize`, `page_description`, the description/canonical/social head, `render_robots`, `render_sitemap`, `sitemap_paths`, `discovery_response`, `local_page_path`, `BRAND_MARK_GRID`, `FALLBACK_FAVICON_DIGEST`, `fallback_favicon`, and the origin threading through the documentation renderers |
| `rust/src/public_site_docs.rs` | `DOC_ORIGIN_TOKEN` and `with_origin`, with the four example hosts replaced by the token |
| `rust/src/public_site_content.rs` | `EffectivePage::slug`, so a canonical cannot name another page's route |
| `rust/tests/public_site.rs` | five integration tests over the head, the two documents, a withdrawn page, and the fallback icon |
| `tests/tooling/test_discovery_metadata.py` | seven guards over the gate, the mounts, the header prohibition, the origin match, the placeholder domain, the icon, and the sitemap vocabulary |

No migration, no configuration leaf, no stored state, and no CSS: the fallback
icon reuses the existing `/site/static/favicon/{digest}` route and the metadata
reuses the existing shell.

## 4. Verification commands and results

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0, no diff |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo check --workspace --all-targets --no-default-features` | exit 0 |
| `cargo clippy --workspace --all-targets --no-default-features -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 107 test binaries, 1622 passed, 0 failed |
| `uv run ruff format --check scripts/ tests/tooling/` | 90 files already formatted |
| `uv run ruff check scripts/ tests/tooling/` | all checks passed |
| `uv run pyright scripts/` | 0 errors, 0 warnings |
| `uv run pytest tests/tooling/ -q` | 369 passed, 1 skipped |
| `uv run python scripts/validate_release_docs.py` | pass, 7 documents checked |

The targets this milestone changed carry their own evidence inside that run:
`tests/public_site.rs` 50 passed and `tests/public_site_content.rs` 17 passed,
each with 0 failed, and `tests/tooling/test_discovery_metadata.py` contributes
seven of the tooling checks.

Every line above was run on the tree that carries every change in this record,
including the governance edits and both guard files; the Rust matrix was re-run
after the last source edit and the tooling suite was re-run once more after this
record was written, so no number above is carried over from an intermediate
state. The first matrix run found two real defects the focused runs had not: the
collapsible-`if` Clippy failure in the documentation test and the registration
allowlist that refused the two new public paths. Both were fixed and every
affected step was re-run rather than the record being written around them.

Nothing here claims a browser session. Each artefact is evidenced by the
rendered response body the integration test asserts, which is what a crawler
receives.

## 5. Invariant review

- The two documents join the operator-public gate as exact literals and stay out
  of the profile-blind list; a `local` instance mounts neither.
- No request header, query value, or visitor-supplied path reaches a canonical,
  a social tag, a sitemap entry, or a robots line.
- The stored page vocabulary stays at eight slugs and the documentation
  vocabulary at six code-owned topics; no stored description and no second store
  were added.
- The sitemap lists only the pages the router mounts, generated from the same
  vocabulary the pages render from.
- The content security policy is byte-identical to before, `img-src 'self'`
  included; the fallback icon is same-origin and carries no script, no `href`,
  no `<image>`, and no `url(`.
- No public page gained a script, a third-party asset, or a new disclosure.

## 6. Failure and recovery review

- Both documents are rendered from code-owned data and the page-enabled flags,
  so neither can fail into a `500`: the sitemap falls back to the same defaults
  the pages use, and a failed state read degrades exactly as the pages already
  did.
- A missing origin removes tags and the sitemap rather than guessing a host, and
  robots advertises no sitemap it does not serve.
- No new task, lock, cache, or writer was introduced; a restart changes nothing
  about what is published.
- A registration page publishes no canonical at all: its query carries a
  one-time token, and a canonical would either drop the token or publish it.

## 7. Migration and compatibility review

No migration and no new configuration leaf. An instance that already set
`[registration].base_url` gains canonical, social tags, the sitemap, the robots
`Sitemap:` line, and instance-aware documentation at once; one that did not gains
the description and the fallback icon, and opts into the rest with the leaf it
already has. Because the origin is read from the projected state rather than from
`[registration].enabled`, a closed registration surface can still publish a
sitemap.

## 8. Security review

- The `Host` header is never reflected: the guard forbids naming it in the
  surface module, and the only origin is the declared leaf. That closes the
  cache-poisoning path a header-derived canonical would open.
- A leaf carrying whitespace or a control character is treated as undeclared
  rather than echoed into a one-line document.
- The favicon fallback keeps `img-src 'self'` and adds no source; the icon is
  served with `nosniff` and `default-src 'none'`, like an operator asset.
- `robots.txt` excludes the console, the API, and the asset routes by name
  never appearing: the root is disallowed and only the public prefix is allowed.
- No new unauthenticated route reads a secret, a credential, or a database row a
  visitor could steer.

## 9. Documentation and operations

- `docs/api-reference.md` gains the two routes and a *Discovery metadata and the
  declared origin* section with the two-state table.
- `docs/deployment.md` states that `[registration].base_url` is the one origin,
  what each artefact needs, and that there is no second leaf to keep in step.
- `architecture/overview.md` adds the two paths to the route topology and the
  public-site documentation module to the review index.
- `architecture/deep-dive-dashboard.md` states the projection, the gate, and the
  reasons.
- `AGENTS.md` carries the rule as a convention, including the header
  prohibition and the same-origin icon.
- `CHANGELOG.md` carries the milestone under Unreleased.

## 10. Unresolved findings

- **Canonical correctness is the operator's to keep.** The declared origin must
  match the host visitors use. A mismatch publishes a canonical pointing at
  another host, and the server cannot detect it: it has no second opinion about
  its own name. The documentation states the requirement rather than the runtime
  guessing.
- **An instance with no `base_url` has no canonical and no sitemap.** That is
  ADR-0025's deliberate limitation, not an oversight.
- **Registration pages publish no canonical.** A one-time token in the query
  makes every correct answer wrong: dropping it names a different page, keeping it
  publishes a credential.
- **`robots.txt` allows the whole `/site` prefix**, so a crawler may fetch
  `/site/register`. The form is public, so nothing is disclosed, but a
  registration path is not something an index needs.
- **The sitemap carries no `lastmod`.** No truthful per-page timestamp exists:
  the code-owned topics have none, and a stored page's `updated_at` would date
  the operator's copy edit rather than the page.
- **No `og:image`.** An operator-editable social image is out of scope in the
  plan, and a code-owned one would ship the same picture for every instance.
- **No structured data, hreflang, or crawler verification token.** All three are
  out of scope, and each would need a decision record of its own.

## 11. Roadmap disposition

M023 is closed. The public-deployment roadmap stays `closing`. Nothing was
promoted: M008 keeps its operational hardware dependency, M010 keeps its
operator-billing-service evidence dependency, and the already-ready M011 and M013
are unaffected. No plan outside this subsystem declares M023 as a dependency, so
no other milestone changed status.

## 12. Registry updates

- `plans/registry.md` adds the M023 milestone row as `implemented`, extends the
  public-deployment subsystem summary with the M023 outcome, adds M022 and M023
  to the closed list on that row, and records the dated M023 closure audit
  paragraph after the M022 one.
- `plans/subsystems/public-deployment-roadmap.md` moves the Milestone 23 row from
  `ready` to `closed` with this record.
- `plans/implementation/public-deployment/023-discovery-metadata-and-instance-aware-surface.md`
  moves from `ready` to `implemented`.
