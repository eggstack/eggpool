# Public Deployment Milestone 17 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/017-public-information-experience.md`

Source decision record:

- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (accepted)

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-17--the-public-information-experience`

Repository baseline reviewed: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus the
uncommitted M012, M014, M015, and M016 change set on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- None. The work is uncommitted on the working tree at the baseline above, as
  the preceding M012, M014, M015, and M016 change set is. No commit was
  requested for this milestone.

## 1. Executive finding

The capability is complete and is proven at three levels: at the HTTP level in
`rust/tests/public_site.rs`, at the source level in
`tests/tooling/test_public_site_surface.py` and
`tests/tooling/test_public_stats_disclosure.py`, and on a live
operator-public instance where an anonymous browser is served the public
documentation section, the statistics page with its chart, and the refreshed
public surface. The closed-profile behaviour is unchanged and is proven both
by the HTTP tests and by a live `local`-profile instance running this same
binary: its anonymous apex still answers 303 to `/login`, its public paths
are still not mounted, and a signed-in operator session still receives the
overview.

This milestone does not claim: that the documentation is operator-editable,
that the statistics window can be widened or a period selected, that the
public site is a CMS, that a public model catalogue or health indicator
exists, or that the stored page vocabulary grew.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| ADR-0019 decision 1 — a code-owned documentation section over six fixed slugs | `rust/src/public_site_docs.rs` (`DOC_TOPICS: [DocTopic; 6]`, slugs `quickstart`, `api`, `clients`, `models`, `limits`, `troubleshooting`); seven routes mounted in the operator-public branch in `rust/src/server/mod.rs`; live `GET /site/docs` returning 200 with six topic cards | pass | The content is compiled into the binary. No stored row, no configuration leaf, and no editor exist for it. |
| ADR-0019 decision 2 — a fixed vocabulary and a bounded block shape | `DocBlock::{Paragraph, List, Code, Facts}`, `DocSection`, `DocTopic` in `rust/src/public_site_docs.rs`; the module's own unit tests; `test_the_documentation_vocabulary_is_compiled_and_not_stored` in `tests/tooling/test_public_site_surface.py` | pass | A topic carries a slug, a title, a one-sentence summary, and sections; a section carries a heading and blocks. |
| ADR-0019 decision 3 — plain text, verbatim code | The renderer escapes text and emits a code block inside a `pre` element; live `/site/docs/quickstart` carrying one `.site-code` block | pass | No Markdown is parsed. The code block is the only verbatim character sequence. |
| ADR-0019 decision 4 — disclosure-safe by construction | `the_documentation_topics_describe_the_public_contract` in `rust/tests/public_site.rs`; the live topic page names the placeholder host `https://gateway.example.com` and the placeholder model `<model-id>` and names no provider, account, operator identity, or credential | pass | The documentation describes the public contract only. |
| ADR-0019 decision 5 — a fixed window whose shape the page shows | `PUBLIC_STATS_SERIES_SQL` in `rust/src/db/repositories.rs` over the same fixed `-24 hours` window with no parameter; `PublicSeriesPoint` and `PublicStats.series` in `rust/src/public_stats.rs`; the live page rendering a 44-rect, 987x309-pixel inline SVG chart with six legend entries; `test_public_stats_series_is_a_fixed_window_projection` | pass | No request can widen the window and no visitor can select a period. |
| ADR-0019 decision 6 — the page states its own freshness | The live page reading "Figures generated at 2026-12-03 21:09:53 UTC, over the trailing 24 hours. The window is fixed and no visitor can change it."; `the_stats_page_publishes_the_summary_the_freshness_line_and_the_chart` | pass | A stale figure is distinguishable from a live one. |
| ADR-0019 decision 7 — markup only, and public HTML forbids script by default | `PUBLIC_CSP` and `public_html_response` in `rust/src/server/dashboard/response.rs`; the policy `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'` measured on all twelve public pages; zero script elements, zero subresources, zero external stylesheets, zero `javascript:` URLs on every public page; `no_public_page_carries_a_script_or_an_external_resource` and `test_the_public_pages_carry_the_public_policy_and_no_script` | pass | The console keeps its own policy, which the module's unit test asserts is different. |
| ADR-0019 decision 8 — every new public path is an exact literal | Seven exact paths in `is_public_site_path` in `rust/src/server/middleware.rs`; `the_public_site_predicate_names_the_documentation_vocabulary_exactly`; `test_every_documentation_route_is_an_exact_public_path`; none added to `is_unconditionally_public` | pass | An unknown topic slug is not public, so it is refused by the normal gate. See section 4. |
| ADR-0019 decision 9 — the visual surface is refreshed in place | The token-driven `SITE_CSS` in `rust/src/public_site.rs`; the live landing page rendering a hero, a nine-card grid, a docs sidebar, tabular numerals, and a footer; measured `overflowX: false` and `scripts: 0` on every public page | pass | The refresh itself added no route, no field, no state, and no behaviour. The seven routes and the series aggregate are the milestone's own scope, not the refresh's. |
| ADR-0019 decision 10 — no configuration leaf, no migration, no stored state | The migration directory still holds exactly 79 files ending at `0079_public_site_content.sql`; no configuration leaf was added; the documentation content is a compiled constant | pass | The deployment profile remains the only switch. |
| The statistics page still publishes no operator-identifying fact | `the_stats_page_publishes_the_model_and_no_operator_identifying_fact`; the live page checked for `m017live-sentinel-provider`, `M017LIVE-SENTINEL-ERROR`, `M017LIVE-SENTINEL-UPSTREAM-REQ`, `m017live-proxy-`, `987654321`, `SENTINEL`, and `<script` — all absent | pass | The seeded sentinel facts never reached the page. |
| The stored page vocabulary stays exactly eight slugs | The existing guard in `tests/tooling/test_public_site_surface.py` still passes; `PAGE_SLUGS` in `rust/src/public_site_content.rs` is untouched | pass | The console editor and its grammar are unchanged. |
| A closed profile serves none of the documentation paths | `a_closed_profile_serves_no_documentation_path` in `rust/tests/public_site.rs`; the live `local` instance answering 401 for every documentation path and 404 for an authenticated request to them | pass | `local` mounts no public route. |
| `local` is behaviourally identical to the baseline | The closed-profile test; the live `local`-profile instance on `127.0.0.1:11888` running this same binary | pass | The anonymous apex answers 303 to `/login`, the public paths answer 401, and an operator session still receives the overview. |
| The route topology documents the new paths | `architecture/overview.md`; `test_the_route_topology_names_every_documentation_path` | pass | All seven paths are named. |
| No public path is a registration path | `tests/tooling/test_registration_surface.py` lists all seven documentation paths in its non-registration set | pass | The registration surface is unchanged. |

## 3. Production implementation evidence

- `rust/src/public_site_docs.rs` (new): `DocBlock`, `DocSection`, `DocTopic`,
  the six-topic `DOC_TOPICS` constant, the static `DOC_TOPIC_STORAGE`, the
  index title and summary, `topic(slug)`, `topic_path(slug)`, and five unit
  tests including `a_documentation_title_never_repeats_a_stored_page_title`.
- `rust/src/db/repositories.rs`: `PUBLIC_STATS_SERIES_SQL`, a `top_models`
  CTE over the busiest 25 models with hourly buckets built by
  `strftime('%Y-%m-%d %H:00:00', r.started_at)` over the same fixed
  `-24 hours` window, taking no parameter.
- `rust/src/public_stats.rs`: `PublicSeriesPoint`, the `series` field on
  `PublicStats`, and the extended unit test over the series constant.
- `rust/src/server/public_site.rs`: the refreshed renderers
  (`render_home`, `render_home_cards`, `page_enabled`,
  `render_docs_index`, `render_docs_topic`, `render_doc_block`,
  `render_stats_summary`, `render_stats_freshness`, `render_stats_chart`,
  `build_stats_chart`, `render_chart_legend`, `render_stats_metrics`,
  `render_stats_models`, `render_footer`), the seven `site_docs_*`
  handlers, and `documentation_page(state, slug)`. The operator's branding
  colours are emitted after the stylesheet so the operator's choice wins.
- `rust/src/public_site.rs`: the token-driven `SITE_CSS`.
- `rust/src/server/dashboard/response.rs`: `PUBLIC_CSP`,
  `apply_public_html_security_headers`, `public_html_response`, and two
  unit tests, one of which asserts the console's own policy is different.
- `rust/src/server/middleware.rs`: the seven exact documentation literals in
  `is_public_site_path`, with
  `the_public_site_predicate_names_the_documentation_vocabulary_exactly`.
- `rust/src/server/mod.rs`: seven routes mounted inside the
  `if public_site { ... }` branch.
- `rust/src/lib.rs`: `pub mod public_site_docs;`.

## 4. Verification commands and results

All commands ran locally in the worktree at the baseline above; none was
skipped.

- `cargo fmt --all -- --check`: exit 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0, no
  warnings.
- `cargo check --workspace --all-targets --no-default-features`: exit 0.
- `cargo clippy --workspace --all-targets --no-default-features -- -D
  warnings`: exit 0, no warnings.
- `cargo test --workspace --all-targets -- --test-threads=1`: exit 0. 107
  targets reported `test result: ok`, 1,583 passed, 0 failed, 2 ignored.
- `cargo test --test public_site -- --test-threads=1`: exit 0, 36 passed,
  0 failed. The target held 29 tests before this milestone.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: exit 0, 326
  passed, 1 skipped. The suite held 321 passed and 1 skipped before this
  milestone.
- `uv run python scripts/validate_release_docs.py`: exit 0, `status: pass`,
  7 documents checked.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0, 84 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/`: exit 0, all checks passed.
- `uv run pyright scripts/`: exit 0, 0 errors.
- `uv sync --locked`: exit 0.

CI parity is claimed for the commands CI runs; the CI workflow itself was not
executed here.

### Live instance observation

A throwaway operator-public instance was rebuilt with the changed binary and
restarted on `127.0.0.1:11887` with an isolated home and configuration
directory (`artifacts/m017-visual/`, untracked). Its profile is
`public-invited`. A second `local`-profile instance was started from the
same rebuilt binary on `127.0.0.1:11888` with its own isolated home
(`artifacts/m017-visual/local/`, untracked) for the closed-profile
counter-check.

Measured over HTTP against the operator-public instance:

| Observation | Result |
|---|---|
| Anonymous `GET /site`, `/site/stats`, `/site/docs`, the six topic paths, `/site/pricing`, `/site/about`, `/site/register` | 200 on all twelve, each carrying all four public security headers — `Content-Security-Policy` (`default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`), `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, and `X-Frame-Options: DENY`. The four headers were measured route by route against the running instance; no route was missing any of them. |
| Anonymous `GET /site/docs/unknown` | 401, `application/json`, 29 bytes — byte-identical to `GET /site/unknown` |
| Every public page scanned for a script element, an external stylesheet, an external `url()`, and a `javascript:` URL | zero of each on all twelve pages |
| Absolute URLs found in the public pages | two per page, both anchor hyperlinks inside the operator's default Terms and Privacy copy (`https://example.com/terms`, `https://example.com/privacy`); no subresource of any kind |

Measured in the in-app browser at a 2019x1136 viewport against the same
instance:

| Observation | Result |
|---|---|
| `/site` | h1 "One endpoint for every model you use"; the navigation lists the eight stored pages (Service statistics, Plans and pricing, About this service, Frequently asked questions, Terms of use, Privacy, Quickstart); the card grid lists nine cards (Documentation, Endpoint quickstart, API reference, Client setup, Models and routing, Plans and limits, Troubleshooting, Pricing, Statistics); the hero carries "Start with the endpoint quickstart" and "Read the documentation"; no card title equals a navigation title; `overflowX: false`; 0 script elements |
| `/site/stats` | summary "Over the trailing 24 hours this instance served 72 requests across 8 models, with 2 errors."; freshness "Figures generated at 2026-12-03 21:09:53 UTC, over the trailing 24 hours. The window is fixed and no visitor can change it."; the measured gap between the freshness line and the "Traffic by hour" heading is 20 pixels; the inline SVG chart holds 44 rectangles at 987x309 pixels with six legend entries and a 0/2/5/7/10 y-axis; ten metric tiles; an eight-row "By model" table; `overflowX: false`; 0 script elements |
| `/site/docs/quickstart` | h1 and title "Endpoint quickstart"; the sidebar lists the six topics with `aria-current` on "Endpoint quickstart"; one `.site-code` block, one `.site-facts` table, four `.site-doc-section` blocks; `overflowX: false`; 0 script elements |

Measured over HTTP against the `local` instance:

| Observation | Result |
|---|---|
| Anonymous `GET /` | 303 with `Location: /login` |
| Anonymous `GET /site`, `/site/stats`, `/site/docs`, the six topic paths, `/site/pricing`, `/site/about`, `/site/register` | 401 `application/json` on all twelve — none is mounted under a closed profile |
| `POST /login` with the operator credential and an `Origin` header | 303, setting the session cookie |
| Operator session `GET /` | 200, the dashboard overview (`id="dashboard-content"`) |
| Operator session `GET /site` and `GET /site/docs/quickstart` | 404 — the paths are not mounted |

### The unknown-topic status difference

An unknown documentation topic is not a public path, because ADR-0019
decision 8 fixes the seven paths as exact literals and forbids a prefix rule.
It is therefore answered by the ordinary gate rather than by a
documentation handler. That gate has two measured outcomes, and both were
observed:

- On a managed instance the request is answered 401 with
  `application/json` and the body `{"detail":"Sign in required"}`, exactly
  like any other unauthenticated path.
- On a legacy-unmigrated instance the gate's legacy branch lets a
  non-sensitive path through to the router's no-route fallback, which answers
  404 with an empty body — byte-identical to `GET /site/unknown` and to
  `GET /admin`.

This is inherited gate behaviour, not a documentation defect, and it is
recorded here rather than papered over: there is no styled 404 page for an
unknown topic. The permanent test
`an_unknown_documentation_topic_is_refused_at_the_gate_on_a_managed_instance`
pins the managed outcome.

## 5. Invariant review

- `local` mounts no public route, reads no public site row, and answers an
  anonymous root with the sign-in handoff exactly as before: unchanged, and
  proven by the closed-profile test and by the live `local` instance.
- The public site stays out of `is_unconditionally_public` and stays behind
  the operator-public profile check before the access-state read: unchanged,
  and the existing tooling guard for it still passes.
- The statistics window stays fixed at 24 hours and no request can widen it
  or select a period: unchanged, and the new series constant carries no
  parameter and is guarded over its SQL text.
- The statistics projection selects no provider id, account name, cost, byte
  count, error string, or request identity, and groups by model id alone:
  unchanged, and the seeded sentinel facts are absent from the live page.
- Public statistics stay off until an operator turns them on, stay cached,
  and stay bounded by the per-IP read budget: unchanged.
- The stored page vocabulary stays exactly the eight slugs, and the console
  editor keeps its grammar: unchanged.
- No secret, prompt, raw body, or payment data entered a row, a log, a
  diagnostic, or a public page: the change writes nothing.
- The `[public_site]` leaves stay restart-required and no leaf was added:
  the change touches no configuration.
- Migrations stay append-only: none was added, and the count stays at 79.

## 6. Failure and recovery review

- The documentation routes are pure reads of compiled content and the
  generation snapshot, so they have no partial-failure state: an unavailable
  generation answers the same unavailable page the other public pages
  answer.
- The series aggregate runs inside the existing cache refresh, so it inherits
  the single-flight refresh, the 60-second TTL, and the per-IP read budget. A
  failed series read degrades the chart, not the page, and a failed refresh
  leaves the previous cache entry in place exactly as it does today for the
  totals.
- There is no new writer, no new lock, and no new cancellation boundary.
- The change holds no state of its own, so there is no duplicate delivery and
  nothing to recover. A restart rebuilds the router from the same validated
  configuration, so the profile gate and the mounts are decided together and
  cannot disagree.
- Malformed input is unaffected: the topic handler resolves a fixed slug
  constant and answers the gate's refusal for anything else.

## 7. Migration and compatibility review

No schema migration, no configuration leaf, no protocol change, and no change
to any inference, billing, or console surface. The migration directory still
holds 79 files and no checksum or runtime-manifest entry changed for this
milestone. The new routes are additive and appear only under an
operator-public profile. The public pages keep their existing paths, content
sources, and status codes. A closed instance is behaviourally identical,
including the 303 to `/login` for an anonymous browser at the apex.

One presentational change is worth naming because it is visible: the public
HTML response now carries its own content security policy instead of the
console's. That is a hardening of the same bytes, not a change to what the
page says.

## 8. Security review

The public surface is gated as before — a profile-gated mount, the
profile-aware predicate before the access-state read, and continued exclusion
from the profile-blind unconditional-public list — and the seven new paths
added no exception to any of the three.

The documentation discloses only the public contract: endpoints, the
credential form, the client-setup path, the routing and limit semantics, and
the status codes. It names no provider, no account, no operator identity, and
no credential, and it uses the placeholder host `https://gateway.example.com`
and the placeholder model `<model-id>`.

The public response policy refuses every source by default
(`default-src 'none'`), allows only the inline stylesheet the page carries
and the instance's own images, and forbids framing. A browser therefore
refuses to run a script on this surface even if one were introduced by
mistake. The console keeps its own policy, which the module's unit test
asserts is different from the public one.

The chart is markup. It is generated server-side from the disclosure-safe
projection and carries no browser-side request. The renderer applies the
ordinary escaping to every text it prints, and a code block is escaped
inside its `pre` element, so it cannot close the element or the document.

The per-IP read budget is unchanged, so a flood of anonymous statistics reads
is denied at capacity rather than displacing a live bucket.

## 9. Documentation and operations

Updated: `architecture/overview.md` (route topology, naming the seven
documentation paths), `architecture/deep-dive-on-prem-user-access.md` (the
code-owned documentation boundary and the title-distinctness rule),
`AGENTS.md` (the new module and two public-surface conventions),
`docs/api-reference.md` (the documentation routes and the distinct
destinations), `docs/deployment.md` (the documentation section and the
title-distinctness rule), and `CHANGELOG.md` (the change under Unreleased).

Guards added: `tests/tooling/test_public_site_surface.py` (four new checks
over the documentation vocabulary, the exact routes, the route topology, and
the public policy), `tests/tooling/test_public_stats_disclosure.py` (one new
check over the fixed-window series constant), and the registration
non-registration set (the seven documentation paths).

Guards unchanged and still passing: the public-site surface guard, the
registration-surface guard, the architecture census, and the
dashboard-parity projection.

Two defects were found by live inspection during this milestone and fixed
before closure, each with a permanent guard:

- The landing page showed "Quickstart" twice with different destinations: the
  navigation's stored page `/site/quickstart` and the card grid's
  code-owned topic `/site/docs/quickstart`. The code-owned topic is now
  titled "Endpoint quickstart"; the stored page keeps its operator-editable
  name. The permanent guard
  `a_documentation_title_never_repeats_a_stored_page_title` compares every
  topic title against every stored page title.
- The measured gap between the statistics freshness line and the "Traffic by
  hour" heading was 0 pixels, because the heading inherited the card's
  margin. The freshness rule now opens the gap; the measured gap is 20
  pixels.

Operations: no new configuration, no migration to apply, no new command, and
no diagnostic. The operator observes the change by opening the instance root
in a browser.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | An unknown documentation topic is answered by the ordinary gate rather than by a documentation handler, so its status depends on the instance's access state: 401 with a JSON body on a managed instance, 404 with an empty body on a legacy-unmigrated one. | A visitor who hand-edits a topic slug gets a gate refusal rather than a styled "no such topic" page. | None required. ADR-0019 decision 8 fixes the seven paths as exact literals and forbids a prefix rule; a styled 404 would require a route and a decision this milestone does not have. Recorded here so the behaviour is expected rather than surprising. |
| low | An operator can rename a stored page into a documentation topic's title, because the stored page title stays operator-editable. | Two labels could coincide again if an operator chooses that name. | None required. The guard covers the embedded defaults, and the operator's own copy is the operator's to name. |
| low | The in-app browser cannot sign in to the console because its form post carries no provenance headers. | The console cannot be exercised through that browser provider; it was verified over HTTP with a session cookie instead. | None for the runtime. A browser-provider property. |

No critical, high, or medium findings are open.

## 11. Roadmap disposition

Milestone closed. The next dependency may proceed: nothing in this roadmap
waits on the public information experience, and it waits on nothing beyond the
closed M005 public-site surface, the closed M015 public stats, the closed
M016 front door, and the accepted ADR-0019.

The blocked-work audit promotes nothing new: public-deployment M008 keeps its
operational hardware dependency and M010 keeps its operator-billing-service
evidence dependency, and the already-ready M011 and M013 are unaffected. The
public-deployment roadmap stays `closing`.

## 12. Registry updates

- `plans/registry.md`: the public-deployment subsystem row stays `closing`
  with M017 named as closed, a new M017 row is added to the milestone table,
  and a dated closure-audit paragraph is added.
- `plans/subsystems/public-deployment-roadmap.md`: Milestone 17 is added
  with its class, objective, dependencies, deliverable boundary, exit
  conditions, and identifier; the milestone status table gains a row for 17.
