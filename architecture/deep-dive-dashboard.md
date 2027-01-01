# Deep Dive: Dashboard and Stats API

Back to [Architecture](README.md). See also the review index in
[overview.md](overview.md) (§§3, 12): §3 is the birds-eye route topology,
this file is the dashboard authority.

`rust/src/server/dashboard/` is the dashboard subsystem (19 files: 9
top-level plus 10 under `render/`). Its `admin.rs` owns bounded user,
profile, usage, audit, and personal-token page handlers; `render/admin.rs`
owns their pure HTML projections. Its `mod.rs` is a
thin facade that preserves the route entry points consumed by
`rust/src/server/mod.rs`. `routes.rs` owns page request parsing and bounded
data gathering; `api.rs` owns dashboard JSON request parsing and projections;
`assets.rs` owns static delivery and the shared `crate::theme` module owns theme
delivery; `response.rs` owns
response/degraded helpers; and `format.rs` owns shared escaping and scalar
formatting. Pure page renderers live under `render/`: `mod.rs` (per-page
dispatch), `layout.rs`,
`overview.rs`, `accounts.rs`, `models.rs`, `telemetry.rs`, `diagnostics.rs`,
`runtime.rs`, and `cache.rs`. They consume gathered snapshots and do not read
database or runtime state. Unit tests remain in `tests.rs` under the same
`server::dashboard::tests` test path. `rust/src/server/health.rs` owns
`GET /v1/healthz`, `GET /v1/readyz`,
`GET /v1/models`, `GET /api/stats/runtime`, `GET /api/stats/update`, and the
authenticated compact `GET /api/status` snapshot plus the authenticated
versioned `GET /api/integrations/v1/profile` (aggregation lives in
`rust/src/operations/status.rs`, sharing readiness evaluation with `readyz`).
The shared server assembly and route topology remain in `rust/src/server/mod.rs`.
Embedded dashboard assets live under `rust/assets/dashboard/static/`
(`dashboard.css`, `dashboard.js`, `chart.umd.min.js`, `favicon.svg`);
`/static/theme.css` renders the selected embedded theme
from `rust/assets/dashboard/themes/`. `rust/src/operations/metrics.rs` and the database
repositories provide bounded, redacted snapshots for request, usage, model,
runtime, health, and routing views.

The dashboard stylesheet sets `min-width: 0` on panels so max-content tables
stay within their `.table-scroll` wrapper on narrow screens. This is the sole
intentional difference from the frozen Python CSS; the Rust asset manifest
pins its corrected bytes. Theme CSS translates the embedded Halloy palette to
the complete 46-variable dashboard contract, including derived chip, tag,
button, link, and heatmap colors.

## Pages and API routes

`rust/src/server/mod.rs::build_router` registers always-on routes
unconditionally (inference at `/v1/chat/completions`, `/v1/messages`,
`/v1/responses`, `/v1/responses/compact`; health/discovery at
`/v1/healthz`, `/v1/readyz`, `/v1/models`,
`/api/integrations/v1/profile`, `/api/stats/runtime`, `/api/stats/update`,
`/api/status`; plus the five statics `/static/dashboard.css`,
`/static/dashboard.js`, `/static/chart.js` (served from
`chart.umd.min.js`), `/static/favicon.svg`, `/static/theme.css`). The
remaining dashboard surface below is dashboard-gated: it is registered
only when `[dashboard].enabled`, for 17 dashboard-gated pages + 8 JSON endpoints.

When `[dashboard].enabled`, the router additionally serves `/`, `/accounts`, `/models`,
`/models/{*model_id}`, `/latency`, `/events`, `/timeseries`, `/bandwidth`,
`/pings`, `/reliability`, `/routing`, `/traces`, `/runtime`, `/cache`, plus
`GET /api/stats/summary` — all rendered server-side from
`db::DashboardRepository` / `db::UsageRollupRepository` snapshots for one
of four validated periods (`1h`, `24h`, `7d`, `30d`; anything else is
`400 {"detail":"Invalid period"}`). `GET /v1/models` stays the standard OpenAI-schema
model list and is always authenticated; the rich sanitized projection is
the separately versioned integration-profile endpoint.

The dashboard chart client also reads `GET /api/timeseries` and
`GET /api/timeseries/grouped`. These are ordinary dashboard-gated read
endpoints: they follow `[dashboard].public`, validate the same four periods,
and return bounded bucket and grouped-series projections from dashboard
usage/request repositories. The grouped endpoint accepts `group_by`
(`provider_model`, `provider`, `model`, or `account`; unknown defaults to
`provider_model`), a bounded `limit` (default 12, clamped 1–25), and
retains the historical `metric` parameter while ranking by request count. It
does not expose request bodies or credentials. Operational
diagnostics such as `/api/stats/runtime` remain separately authenticated.

Runtime and Cache pages share bounded owner projections with these five
dashboard-gated compatibility routes: `/api/stats/transcoding`,
`/api/stats/cache-observability`,
`/api/stats/canonical-request-segmentation`, `/api/stats/cache-stability`, and
`/api/stats/request-shaping`. They read finalized request counters and
segmentation/cache aggregates from `DashboardRepository`; process task,
generation, reload, and metrics-write facts come from the process-owned
`RuntimeDiagnosticsSnapshot`. Grouped request dimensions are capped at 100
keys where grouped projections are available, and hash columns, opaque
summaries, raw bodies, credentials, and cache keys are never read for these
views. The payload publishes no hit-rate figure: it carries the canonical
cache-read share and nothing named after a hit rate. Metrics not owned by
the current runtime (such as outbound pool build/request counts) are rendered
as not collected rather than as zero.

Runtime process age, parent PID, daemon hint, and host platform are read from
the current process. Linux load average is read from `/proc/loadavg`; hosts
without that safe snapshot source report load average as unavailable. The
dashboard does not spawn host utilities or add unsafe process APIs for this
observation.

The dashboard is observational: it does not alter routing, quota, health, or
provider state. Authenticated operational endpoints return metadata-only
responses, and rendering escapes operator/provider-controlled values. Runtime
and generation views distinguish active and retiring ownership without exposing
raw prompts, credentials, cache keys, or provider bodies.

The admin/member surface is owned by `dashboard/admin.rs` and the pure
`render/admin.rs` renderer. `/users`, `/profiles`, and `/admin/audit` are
registered only with the dashboard. `/my-account`, `/my-account/models`, and
`/usage` are browser-session routes; all remain private after identity
initialization even when `dashboard.public = true`. Admin handlers require an
active admin browser principal and every mutation checks same-origin plus the
session-bound CSRF token. Agent credentials cannot enter this surface.
Personal credential plaintext is rendered only in the creation response,
which is `no-store`; subsequent account reads contain only bounded labels and
metadata. The persistent audit projection stores actor, action, target kind,
target ID, and time, without request content or secrets.

## Rendering and themes

Pages share one layout (`render_dashboard_layout`) with period/theme
selectors, auto-refresh footer, and preloaded static assets. All dynamic
values pass through `html_escape()`; embedded chart JSON passes through
`grouped_timeseries_json()` (deterministic field ordering) plus
`escape_script_end_tags()` (case-insensitive `</script` neutralized as
`\u003c`). Model links use percent-encoded path
components (`query_component`). DB failures degrade to a bounded
`503 {"status":"degraded","reason":"dashboard data unavailable"}` — never
a stack trace or raw error.

`THEME_NAMES` holds 51 choices (`default` plus 50 named files); the
configured default is `Cyber Red` (`DEFAULT_THEME`, matching
`DashboardConfig::theme`). Unknown theme names fall back to it, and
`[dashboard].themes_dir` is a deprecated no-op: themes always come from
the embedded `rust/assets/dashboard/themes/*.toml` set parsed into CSS
variables. Static assets carry explicit cache headers; failures to read
dashboard data never block inference.

### Public site appearance editor

The administrator's `/admin/site` (“Public site content”) form owns the public appearance
controls alongside site copy. Its theme picker offers **Public default**, **Match the console
theme**, and then `rust/src/theme.rs::THEME_NAMES`. The three stored states are deliberate: an
empty value renders `theme.rs::PUBLIC_DEFAULT_PALETTE`, `console` renders
`[dashboard].theme`, and a bundled name renders that theme; a name that is none of them
normalises to the public default. The public default is code-owned because a theme tuned for a
dense console is not a reading surface, and an instance that was never edited must still ship a
composed public face. A theme-projected neutral is capped at 12% saturation before it seeds
anything; an operator's own stored colour is never capped.
The color fields are `primary_color`, `accent_color`, `page_color`, `surface_color`,
`surface_alt_color`, `text_color`, `muted_color`, and `border_color`: they control the primary
action, accent links/actions, page canvas, card and tinted surfaces, body and muted text, and
surface borders. The primary and accent baselines are the configured `[public_site]` values when
set and the active public theme when not, which is what lets an instance that configured no
brand colour render the designed accent; the other roles inherit from the active public theme. Each “Inherited baseline” hint names the
color actually rendered, after readability adjustment. Clearing a field removes its override.

The public renderer reads the stored appearance per request, so a save is live without a
restart. `rust/src/theme.rs` owns the public palette projection and readability derivation;
stored colors enter that same derivation as seeds rather than bypassing it.

### Discovery metadata and the declared origin

Every public page carries a meta description built from its own stored subtitle, or the
branding intro when the subtitle is blank, or its title when both are: one bounded line,
whitespace collapsed, cut on a character boundary. `rust/src/server/public_site.rs`'s
`render_shell` takes a `PageIdentity` — title, description, and the page's own route — and
emits the canonical and the Open Graph and Twitter tags only inside the
`page.path.zip(site.origin.as_deref())` match, so a page without an origin states its
description alone rather than a guessed URL.

The origin is `ServerState::public_origin`, a projection of `[registration].base_url` with the
trailing slash removed, where a leaf carrying whitespace or a control character counts as
undeclared. It lives on the state rather than a request because the `Host` header is
caller-controlled, so a canonical built from it would be a cache-poisoning vector for any
proxy in front of the instance. `local_page_path` owns the mounted route per slug and
`page_route` layers the operator's external legal document on top for links only, so a
canonical and a sitemap entry always name this instance.

The two discovery documents read no row beyond the page-enabled flags, so neither can fail
into a `500`. `/site/robots.txt` allows `/site` and disallows the root — naming neither the
console nor the API — and appends `Sitemap:` only when an origin exists; `/site/sitemap.xml`
answers `404` without one, because a sitemap of relative URLs is invalid. `sitemap_paths`
reads `PAGE_SLUGS` and `topic_path`, so the document cannot drift from the routes the router
mounts. A registration page passes `PageIdentity::without_canonical`, since its query carries
a one-time token a canonical would either drop or publish, and the favicon fallback is a
code-owned digest on the same route as an operator icon because `img-src 'self'` would refuse
an embedded one.

### Bounded operator reads and billing diagnostic states

`/admin/users` and `/admin/plans` issue a constant number of database operations
independent of the bounded row count instead of awaiting per-row detail reads.
User facts are fetched in grouped batch operations (spend preferences, budget
rules, credentials, stored upstream grants, bindings, and profile assignments)
through the owning repositories, and plan details are fetched through one
`CommercialPlanService::details` call; ordering, the 500-user page limit, form
fields, authorization, and degraded error text are unchanged.

`/admin/billing` replaces request-time full-history aggregates with the bounded
diagnostic summary read and explicit state labels. An unavailable or
not-yet-computed summary renders an explicit unknown warning, an active refresh
renders its completed-scan progress, a stale snapshot renders its completion
timestamp and is labelled as the last complete snapshot rather than current
zeros, and a truncated findings list names the total mismatched bucket count.
The page also keeps its existing bounded 200-row settlements and balances lists.
No handler in `dashboard/billing.rs` or `health.rs` may call
`delivery_counts`, `unbillable_request_count`, or `reconciliation`.

### Plan authoring in the console

`/admin/plans` is the primary authoring surface for a plan. Its create and edit forms post to
`/admin/plans/create` and `/admin/plans/update`, which pass the CSRF check and the administrator
fence and then call `CommercialPlanService` under `with_browser_admin_session`. No handler
writes the plan tables directly: validation, the `plan.create`/`plan.update` audit rows, and the
version bump stay single-sourced with the CLI, and the console's limit editor is the CLI's own
`parse_limit_spec` grammar, so the two surfaces cannot drift. Stored limits round-trip back
through that grammar, so an edit starts from what is stored instead of from a default. A
rejected submission renders the service's refusal and leaves stored state unchanged.

The public projection lives in `rust/src/public_site_content.rs`. `listed_plans` reads the
listed plans with one `LEFT JOIN commercial_plan_limits` and groups in Rust; it selects neither
`policy_profile_id` nor `enforcement`, so the page publishes the offer without the policy.
`public_rates` reads the highest `billing_tariff_revisions` revision and aggregates per
`model_id` alone — the maximum per component, `upper_bound` when the tuples disagree, and
`free` only when every row is free — and it omits `provider_id`, because routing is load-based
and a visitor cannot pick a cheaper provider. Both reads run per request; neither is cached,
and neither has a configuration leaf or a second store.

### Console model-information facts form

`/admin/models/{id}` offers the operator facts form only to an administrator and
only for a model the catalog knows. When the catalog knows a model that has no
canonical row, a bounded `catalog_model_exists` check reaches the same form, and
the draft comes only from `show_model_info_override_facts`, one row read of the
stored override columns (`family`, `display_name`, `notes`) that never
synthesizes catalog values. The copy states that only the display name is
published on the model's public page while the model is in the published
offering and that a routing-policy metadata overlay takes precedence over a
stored or configured name; that family, license, and operator note are console
and CLI metadata rather than public fact-sheet keys; that a blank field leaves
its existing value unchanged; that benchmark visibility hides every benchmark
source for the model while its rows stay stored and republishable; and that
publication grants no access and an unheld fact reads as unknown rather than
zero. The existing audited POST (`/admin/models/facts`) keeps its CSRF-first
and administrator fence, refuses an unknown model without writing, and records
`model_info_facts_set` or `model_info_benchmarks_visibility_set`. A public or
read-only dashboard renders no operator form.

### Public page reads, revalidation, and cache exclusion

Visitor-independent public pages compose their stored reads into bounded gate
acquisitions instead of one acquisition per stored piece. `site_content` reads the stored
site state, the fixed page set, and the operator's markdown page summaries inside one
`Database` acquisition, and each owner keeps its own statement and its own fallback.
`published_models` reads the operator's declaration, the durable catalog rows, the active
tariff's rates, the bounded stored operator display names, and, for a page that renders
them, its bounded benchmark rows inside one acquisition; catalog `capabilities` and
`source_metadata` JSON is parsed only for the catalog rows the rendered page reads — every
published row for the directory, one row for a model page, the resolved pair for a
comparison, and none for the sitemap — never for the whole catalog or the whole published
set. The stored display-name lookup is one parameterized query keyed by the offering's
published model ids inside that same acquisition, so it is never per-model; a failed read
falls back to the configured override, the catalog name, or the identifier, and a
directory or sitemap request still reads no benchmark rows. A page combining the
shell and the published set — the directory, a model page, and the comparison page — takes
at most two acquisitions: one for `site_content` and one for `published_models`, with the
model or comparison page's benchmark rows read inside the published-set acquisition. The
pricing page takes its shell plus its two fresh projections on every request; neither
`listed_plans` nor `public_rates` is cached, precomputed, or reused across requests.

Eligible public HTML carries a fresh strong `ETag` and `Cache-Control: no-cache`: the
landing page, documentation index and topics, model directory, model pages, comparison
page, fixed informational pages, and operator markdown pages. The validator is derived
from the exact fresh inputs that determine the document (stored site content, appearance,
generation configuration, published offering, catalog facts, rates, benchmark rows, and
the page's own query input such as the comparison pair). A matching `If-None-Match`
answers `304` before rendering and keeps the public security headers; any input change
changes the validator on the next request, with no TTL hiding an edit. Responses carrying
per-request or session state keep no validator and no shared cache header: the pricing
page, statistics page, registration and sign-in surfaces, member and console pages,
assets, robots, and sitemap remain unconditional (assets keep their digest-qualified
immutable rule).

The validator also folds a code-owned presentation revision,
`rust/src/public_site.rs::PUBLIC_PRESENTATION_REVISION`, over the public
stylesheet and the public and member renderers. A stored-input or query change
already alters the tag on the next request; a code-only presentation change
now invalidates a visitor's old validator too, so a matching `If-None-Match`
turns into a whole `200`. The revision is folded into `PageValidator::new`
before the conditional check, so a matching request still answers `304` before
rendering. The revision never reaches the palette: `theme_variables` keeps its
52 variables, `public_palette` keeps reading the raw table, and every bundled
theme's public palette digest stays pinned.

Public presentation rules:

- **Metric strip.** `.site-metrics` is one strip divided by hairlines, not
  isolated cards. A phone renders two columns and an odd last metric spans
  both columns; at desktop widths an eleven-metric strip becomes a four-column
  grid so it never leaves a single-metric row. Label and value bottom-align,
  and a wrapped unit label stays with its own value.
- **Sticky first column.** `.site-table-wrap` keeps its width floor and
  horizontal scroll, and its first column sticks at the inline start with the
  existing surface and table-header tokens and hover treatment.
- **Block links.** The model breadcrumb links, the directory row model links,
  and the registration sign-in prompt reach 44px; prose links stay inline,
  and only the standalone prompt carries `.site-block-link`.
- **Display names.** `public_model_facts::resolve_display_name` is the one
  precedence for a published model's label: the routing-policy metadata
  overlay, then the stored `model_info_overrides.display_name`, then the
  configured `[model_info.overrides].display_name`, then the catalog name;
  blank or whitespace values count as absent, the three operator tiers carry
  `OperatorDeclaration`, and the catalog tier carries `UpstreamCatalog`. A
  name is reflected only for an identifier in the current published offering:
  an unpublished identifier keeps its identifier and renders no page. The
  directory, model page title and crumbs, comparison selector options,
  headers, fact row, and benchmark names, statistics leaderboard and
  chart-aligned table headers, legend names, tooltip lines and bucket
  aria-label descriptions, and pricing rates all read that resolved display
  name, and the published set never changes. The chart and comparison
  selector keep the raw percent-encoded identifiers as values for series
  matching, segment classes, ordering, and selection keys, and the comparison
  validator folds the resolved option label, model label, and benchmark model
  name so a rename invalidates the cached page.
- **Fact provenance.** A fact that carries a non-empty `Fact.source` renders
  that source visibly in the fact sheet's Meaning cell, escaped once through
  `html_escape` in the existing quiet `.site-note` typography; a fact with no
  source adds no markup, and no fact key, class, definition, column, palette
  colour, script, or asset is added. The model validator folds the rendered
  `fact.source`, and the comparison fact rows render no source.
- **Scrollable rows.** `.site-nav` scrolls horizontally and uses a thin
  scrollbar gutter, so the public and member navigation rows stay compact on
  classic-scrollbar hosts while every destination remains a 44px target.

Legacy auth posture: `[dashboard].public` defaults to `true`, so ordinary
pages and non-sensitive stats data in `legacy_unmigrated` deployments render
without an API key. After identity initialization, dashboard pages and every
`/api/*` route require a browser session regardless of this setting; agent
tokens remain limited to inference, model discovery, and the integration
profile. `eggpool dashboard public --off` retains its legacy behavior, while
`eggpool users enable-managed` requires `dashboard.public = false` before the
managed transition.

## Presentation and accessibility contract

Every dashboard surface an administrator or a member can reach is a complete
page, not a fragment.

- **Theme delivery.** Every shell links both `/static/dashboard.css` and
  `/static/theme.css?theme=<name>`, and resolves the name through
  `selected_theme()`. An unknown or absent `theme` parameter falls back to
  `DEFAULT_THEME`, so the page always resolves a complete variable set and
  never renders an invalid `var()`. The on-prem shells (`/usage`,
  `/admin/audit`, `/my-account`, `/my-account/models`, and the one-shot
  personal-token page) use `dashboard_standalone_page()`, which is exposed as
  `pub(in crate::server)` only; the one-shot token page keeps its bare shell
  but still resolves the theme.
- **Console text projection.** The console theme stylesheet is built from
  `theme.rs::console_theme_variables`. Every non-text declaration stays as the
  theme wrote it, except a nav-hover surface moved away from the bar when no
  single text colour clears both; each of the 19 text roles in
  `CONSOLE_TEXT_ROLE_BACKGROUNDS` is moved to the nearest colour that clears
  4.5:1 against every surface the role sits on. `theme_variables` stays the
  raw seed/pill table and the public palette's only input, so the 52-variable
  set and every public palette digest are unchanged.
- **Buttons and forms.** A zero-specificity `:where(button)` rule gives every
  ordinary console button the theme's button background, border, and text, a
  pointer cursor, a 44px minimum height, and a focus ring; component rules
  (`.filter-form button`, `.topnav-refresh`, `.topnav-burger`,
  `.number-stepper-btn`, `.show-disabled-toggle`) keep their own treatment,
  and the topbar refresh keeps its dense 32px box. `.form-stack`,
  `.form-field`, and `.field-help` place a label above its control with help
  below; `/admin/site` and the `/routing/policy` exposure control use them.
- **Cards.** `.cards` is a two-column phone grid whose odd last card spans
  both columns; the desktop grid stays auto-fit.
- **Disclosures and empty states.** `/admin/site` keeps its settings form
  visible and wraps each of the eight page editors in a closed native
  `<details>` whose summary names the page; `/admin/timeseries` wraps its
  grouped detail table in one `<details>` while the controls, chart, and
  aggregate table stay visible. `.empty-row` gives `/admin/billing`'s four
  tables a textual empty state when the store holds no row, never a
  header-only body.
- **Navigation row.** From 761px up `.topnav-menu` is one horizontally
  scrollable row with a sticky `.topnav-links::after` edge cue in the
  `--topbar-bg` surface; the theme selector is a sibling after the link
  scroller so it never scrolls out of reach. Every destination is a 44px
  target at every width; the burger is hidden above 761px and reveals all 24
  destinations below it.
- **Sticky table column.** The first column of `.table-scroll` sticks at the
  inline start using the existing surface and table-header tokens and hover
  treatment.
- **Quiet surface.** The `body::before` scanline overlay and the
  `.egg-background` watermark and its shapes are removed from the stylesheet
  and the layout; no decorative pseudo-element or watermark SVG remains.
- **Navigation chrome.** Operator pages render `DASHBOARD_NAVIGATION`, so
  an administrator always has a route back to the overview. Member pages for
  `/my-account`, `/my-account/models`, and `/usage` render the member set:
  My account, My models, Usage, and Password. An administrator viewing those
  same pages keeps the operator set.
- **Table chrome.** The stylesheet scopes the table chrome to `table.data`.
  Every emitted dashboard table — including the `/admin/registration` summary
  table — is opened through `DASHBOARD_TABLE_OPEN` or
  `DASHBOARD_TABLE_OPEN_COMPACT` inside a `.table-scroll` region, or handed to
  `scroll_table`, which supplies that region. A source-level guard scans all 16
  dashboard markup sources, checks both the shared opening markers and raw
  `<table` opening literals, and fails on a table outside a scroll region or a
  table opened any other way; only the two shared-constant declarations are
  exempt from the raw-opening scan.
- **Status pills.** The pill foregrounds are theme-derived: `--pill-neutral`,
  `--pill-success`, `--pill-info`, `--pill-warning`, `--pill-sparse` and
  `--pill-error` are computed in `theme_variables()` from the theme's own
  `--color-success` / `--color-warning` / `--color-error` / `--color-info` /
  `--text-muted` tokens, moved to a lightness that clears WCAG AA (4.5:1)
  against `--card-bg`, and placed on a lightness ladder so two roles never
  collapse onto one colour. The guard in `rust/src/theme.rs` measures the values the
  server serves, so a theme change cannot silently invalidate it, and it
  rejects a deliberately failing colour.
- **Chart surface.** The chart loading path ends in a rendered chart or an
  explicit failure. The payload is fetched once and cached; the wait for the
  chart runtime is bounded and states its failure rather than leaving an
  indefinite "Preparing chart…". The fallback never re-fetches the payload
  and never arms a timer that outlives the canvas it updates.
- **Accessibility.** Every chart canvas carries `role="img"` and an
  `aria-label`; the chart loading shell and `#dashboard-updated` are live
  regions; the skip link is the first focusable element and targets
  `<main id="dashboard-content">`; the navigation links, the refresh control
  and the selectors carry visible focus indicators; and the print stylesheet
  drops the page background, the sticky topbar and the decorative overlay.
- **Query parameters.** The theme picker is a GET form, so it carries the
  page's other query parameters as hidden inputs; switching the theme no
  longer discards the operator's filters.
- **Usage cap.** The usage queries apply `USAGE_ROW_CAP` rows, and the page
  derives its truncation disclosure from that same cap, so a truncated table
  says so.

### Public member surface

The signed-in member's pages (`server/member_surface.rs`) render in the public
design language with the public stylesheet and no console stylesheet, and carry
no validator. Every member-visible count and token figure is grouped through
`public_site::group_digits`, every USD amount goes through
`dashboard::format_microdollar_usd`, and no member-visible label says
"microdollar"; an absent value reads a dash. The request log renders
`REQUEST_LOG_PAGE_SIZE` (25) rows per page with the same `Older requests`
cursor link above and below the table, keeping the member scope, the
logical-request predicate, and the fixed columns. The password form places its
label above the control, states `Use at least 12 characters.` in a
`.field-help` line tied to `new_password` by `aria-describedby`, and has no
confirmation field. The client-configuration page carries an index of eleven
links above eleven native `<details>` blocks; all eleven targets, snippets,
the `EGGPOOL_API_KEY` name, the declared origin, and the standalone links
remain, and toggling needs no script.

The member models page (`/my-account/models`) renders one shared model-list
entry per authorized model from the bounded published-member projection: an
authorized model that is published while the public surface is mounted shows
its resolved public display name, its identifier when distinct, and a
percent-encoded link to `/site/models/{id}`; a non-published authorized model
stays identifier-only with no link and no public facts, and a projection read
failure falls back to identifiers only. The admin console branch renders the
same entries, keeps identifiers visible, and emits no link on a closed
instance. The projection reuses the existing offering/catalog read in one gate
acquisition with fixed queries, no per-model query, and no benchmark read;
`member_surface::models_body` stays server-rendered and script-free.

The retired surface is guarded: the stylesheet selectors and the script
exports that no renderer produces are listed in `rust/src/server/dashboard/tests.rs`
and a test fails if one comes back.

## Safety invariants

`dashboard.store_request_content` is validated `false`: request content
must not be persisted. Operator surfaces (`operator.rs` explain/cost/
transcoding services, `explain_dashboard` query plans) stay
presentation-light and secret-free. The native server owns route
registration and static asset delivery. Changes to
dashboard assets or API contracts must update the Rust asset manifest and the
corresponding Rust integration tests. An embedded asset that changes also
changes its divergence from the frozen Python oracle, and that divergence is
recorded with one reason per divergence in
`scripts/dashboard_parity/browser.py`: `ORACLE_CANDIDATE_CORRECTIONS` maps a
path to the tuple of reasons for that path's divergences, and the asset
inventory fails when a divergence has no reason or a path records the same
reason twice. Dashboard handlers remain observational
and do not become a second runtime authority.

## Overview, Accounts, and Models projections

`DashboardRepository` and `UsageRollupRepository` provide bounded historical
usage, per-account/model/IP aggregates, events, pings, token activity, and
latency percentiles. Overview and account renderers take enabled state from
the account configuration/database projection and health/backoff state from
the current router health snapshots. Persisted pings are used only when no
live snapshot exists; a newer live snapshot wins over an older successful
ping. Model availability follows the current catalog resolution result, and
model metadata/pricing/benchmarks come from the existing model-info and
pricing owners. The overview token calendar is built from the 180-day rollup
projection and uses the selected embedded theme palette.

Some fields from the retired renderer have no corresponding current source.
Request-shaping/compression policy, provider cache-hit denominators, account
budget status, and a missing live account health snapshot remain unavailable;
with no persisted eligible-input denominator, the payload publishes no
hit-rate figure at all.
Model routing priority comes from the active generation's provider
configuration. Renderers preserve an explicit unknown value;
they do not infer these facts from request counts, model ordering, or an
absence of errors. Catalog resolution can also differ from the retired
renderer's broader “available” label: the current label reflects whether the
configured model resolves through the Rust catalog and can be routed.

Dashboard HTML does not add persistence or provider probes to fill these
gaps. The page handlers project owner-maintained snapshots, while read/query
costs remain bounded on the shared SQLite gate. The work package, acceptance
criteria, and evidence requirements are tracked in
`plans/implementation/dashboard/003-overview-account-model-parity.md`.

The basic dashboard summary computes streamed TTFT p50/p99 on the existing
serialized database worker. Below 50,000 eligible TTFT rows it keeps the
ordered-offset query path. At 50,000 or more eligible rows it uses a grouped
frequency/window query so the three percentile lookups do not each sort the
full eligible population. Both paths use the same time bounds and percentile
ranks; this remains a query-only optimization with no additional database
connection, distinct-cardinality selector, or index.

## Single-source derivations

A dashboard fact that two surfaces report is derived once and consumed by
both. The milestone that reconciled them is
`plans/implementation/dashboard/013-observation-projection-derivation-reconciliation.md`.

**Transcoding.** `TranscodingSummary` in `rust/src/db/domains/dashboard.rs` is the
only owner of the transcoding derivation. `eggpool stats transcoding` and
`/api/stats/transcoding` both read it, so the two surfaces report the same
counts and the same `client→upstream` breakdown. The population is the
finalized requests of the selected period: a pending request has no upstream
protocol yet, so it is neither a native nor a transcoded observation. A
request is transcoded when the protocol its client spoke differs from the
protocol it was finally sent with; the persisted `transcoded` column is a
materialized copy of that predicate, so the derivation reads the protocol
columns and the copy stays redundant rather than authoritative. The native
count is the total minus the transcoded count.

**Cache-read share.** The overview, summary JSON, account/model tables, and
cache page use the shared projection: cache reads divided by uncached input
plus cache reads. Cache writes are excluded. Rows predating the canonical
input-token convention retain their earlier convention, so a mixed window
can understate the share; a zero prompt-token denominator remains empty in
the account/model tables.

**Time to first token.** Both timeseries endpoints read the raw `requests`
table and average the first-byte duration over the streamed rows that carry
a first-byte observation. The grouped projection used to prefer the
`usage_rollups` table, which is a lossy aggregate flushed on its own
schedule, so its reported average changed as soon as a rollup appeared; it
now weights each group's average by its first-byte observation count rather
than by its request count. The rollup schedule and the persistence layout
are unchanged, and the rollup table still backs the bandwidth and token
calendar projections.

**Routing-policy facts.** The mode, cache-metric, compression-metric,
stable-prefix-hash, and compression-policy facts the dashboard reports are
derived from the routing module's own reported score surface
(`RoutingCapabilitySurface`): a capability the router does not implement
cannot appear as a score component, and adding one later changes the
reported value without touching the dashboard. `routing_policy_guard`
compares the reported projection against that source and names every
divergence it finds.

**Bounded lookups.** The telemetry renderer resolves every month label
through the total `month_name` lookup, so no month value can index a month
array out of bounds.

## Telemetry, Routing, Reliability, and Traces projections

M004 telemetry pages are projections of persisted request attempts, requests,
provider pings, routing decisions, usage rollups, and operational events.
Their repository reads are bounded: dashboard request/event/ping tables cap
at 100 rows, operational summaries at 25 event types, recent operational
events at 25 rows, routing selections at 100 groups, latency percentile groups
at 400, timeseries detail groups at 200, and bandwidth activity at 180 daily
rollups. The routing page reads persisted decisions; it never repeats account
selection or retry policy. The routing trace panel reports configured mode
and rate; writer counters remain unavailable when the runtime has no
authoritative writer snapshot.

Startup recovery records one `crash_recovery` operational event from the
runtime lifecycle recovery owner, with only interrupted-request,
released-reservation, and distinct affected-account counts. The reliability
page aggregates those safe JSON facts and caps recent event details at 200
characters. Trace rows intentionally omit request bodies, prompts, tool
arguments, raw error messages, client IPs, and cache keys; they expose only
bounded request/attempt metadata already persisted in the dashboard model.
Latency and timeseries values use persisted request/attempt observations;
bandwidth uses byte totals from bounded rollups. Missing live/runtime facts
remain unavailable rather than being inferred by page rendering.

The milestone evidence and source-to-panel review are recorded in
`plans/closure/dashboard/004-status.md`.

## On-prem admin and member browser qualification

The frozen Python oracle in `scripts/dashboard_parity/` only ever implemented the
historical M001-M012 pages. It is therefore the reference for those routes alone
and is never reopened as evidence for the on-prem user-access pages. Those pages
are owned by EggPool and are qualified by `scripts/dashboard_parity/on_prem.py`,
which starts one managed instance, bootstraps an administrator through
`eggpool users bootstrap`, and drives a real browser through both roles against
a Rust-owned approved reference at
`tests/fixtures/dashboard-on-prem-browser/reference.json`.

Browser sign-in is gated by `server::auth::same_origin`. A same-origin browser
form POST sends `Origin` and `Referer` together, so every provenance header that
is present must agree with the request `Host`; duplicated or userinfo-bearing
provenance still fails closed. Accepting only a lone `Origin` would have rejected
every real browser while still admitting a bare `Referer`.

## Verification

```bash
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test status_command -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib server::dashboard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
uv run python scripts/qualification_dashboard_parity.py --screenshots
uv run python scripts/qualification_dashboard_parity.py --shutdown-restart
uv run python scripts/qualification_dashboard_parity.py --skip-build --on-prem
```
