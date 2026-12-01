# Public Deployment Milestone 005 — Public Site Surface and Operator Customization

Status: implemented

Repository baseline: `3ac4f8b8` plus the uncommitted M001/M002 change set in
this worktree (schema head v70; see
`plans/closure/public-deployment/001-status.md` and `002-status.md`).

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-5--public-site-surface-and-operator-customization`
- `plans/subsystems/public-deployment-roadmap.md#5-target-architecture`
- `plans/subsystems/public-deployment-roadmap.md#6-dependency-graph`
- `plans/subsystems/public-deployment-roadmap.md#8-cross-cutting-requirements`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 13: profile separation and fail-closed exposure)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`,
  decision 1 (opt-in operator-public profiles), decision 2 (`local` remains
  canonical and unaltered), decision 6 (TLS termination, ingress, and abuse
  filtering stay operator-owned at the edge). Decision 6 is why this
  milestone adds no ingress and no ACME client. No further ADR is needed.

Primary class: capability

## 1. Objective

A public page set — landing, pricing, and an entry point to sign-in — plus a
bounded operator branding surface, served only under an operator-public
deployment profile, rendered from immutable published-generation data, with
embedded defaults that always produce a complete page.

## 2. Why this milestone is ready

M001 is closed (`plans/closure/public-deployment/001-status.md`), so
`DeploymentProfile`, `is_operator_public()`, the profile on
`RuntimeGeneration`, the generation-factory gate, and the
`deployment.profile` restart classification exist and are tested. M005 is a
consumer of that profile; it adds no prerequisite to the validator and no new
durable fact.

The interface dependencies named by the roadmap are stable: the response
helpers in `rust/src/server/dashboard/response.rs`, the escaping helpers in
the render modules, and the `include_bytes!` asset pattern in
`rust/src/server/dashboard/assets.rs`. M005 reuses the helpers and the
response shape; it does not change admin rendering, the admin route table, or
the admin asset set.

**Reachability, stated up front.** No operator-public profile can start in
this release (`check_prerequisites` returns `Unimplemented`), so the route
surface cannot be exercised through a started public instance. It is
exercised at the router level instead: `build_router` consumes a `ServerState`
built from a `Config`, and the existing server tests already construct
`ServerState` literals directly. M005's evidence is therefore router-level
requests plus a resolver unit surface, and the closure record must not claim
an end-to-end run of a public profile.

## 3. Current implementation evidence

**One router, one dashboard group.**
`rust/src/server/mod.rs::build_router` (around line 1304) builds a single
Axum router. `/v1/*` inference and status routes are always mounted;
`/static/dashboard.css`, `/static/dashboard.js`, `/static/chart.js`,
`/static/favicon.svg`, and `/static/theme.css` are always mounted; `/login`,
`/account`, `/account/landing`, `/account/password`, `/my-account`,
`/my-account/models`, `/account/tokens*`, `/usage`, and `/logout` are always
mounted; the admin group — including `/` itself and every `/admin/*`
mutation — is mounted only when `state.server.dashboard_enabled`. There is no
host-based or path-prefix split, and no public page exists.

**Authentication is state-aware, the public list is not.**
`rust/src/server/middleware.rs::is_unconditionally_public` recognizes exactly
`/v1/healthz`, `/v1/readyz`, `/static/*`, and `/login`, and takes no state, so
it cannot express a profile-conditional surface. `authenticate` (around line
5) returns early for that list and then reads
`crate::identity::access_state(&state.database)` for **every other request**
before deciding anything; in managed mode a request without a session cookie
falls through to `unauthorized("Sign in required")` (or a sign-in handoff
redirect). A public page added only to the router would therefore be rejected,
and would acquire a SQLite dependency it does not need.
`requires_auth` (around line 370) returns `false` for paths it does not
recognize, so mounting — not the auth middleware — is what keeps a new path
off a `local` instance. `admit_inference_body` returns immediately for any
path `is_inference_path` does not match, so a public `GET` takes no generation
lease and no body budget.

**Server state.** `ServerState` (around line 781) holds `api_key`,
`dashboard_enabled`, `dashboard_public`, `dashboard_theme`,
`dashboard_refresh_interval_s`, `configured_server_threads`, `database_path`,
`trusted_proxy_ips`, `allow_insecure_web_auth`, and `started_at`, and is built
by `ServerState::from_config` at four production sites (440, 853, 879, 1039)
plus five test literals (`rust/src/server/auth.rs` four,
`rust/src/server/middleware.rs` one). No profile is present on it today.

**Assets and responses.** `rust/src/server/dashboard/assets.rs` embeds four
static files with `include_bytes!` and serves them through
`rust/src/server/dashboard/response.rs::static_response(body, content_type,
cache_control)`, which sets only content type and cache control.
`html_response` adds `apply_html_security_headers`
(`x-content-type-options: nosniff`, `referrer-policy: no-referrer`,
`x-frame-options: DENY`, `content-security-policy: frame-ancestors 'none';
base-uri 'none'; form-action 'self'`).

**The admin shell is not reusable.** `rust/src/server/dashboard/render/layout.rs`
hardcodes the `EggPool` brand in `standalone_page` and
`render_dashboard_layout` and always emits the admin or member navigation
(`dashboard_navigation_markup`, `member_navigation_markup`). The public pages
must not reuse those shells; only the escaping helpers are shared, and they
live in `rust/src/server/dashboard/format.rs` as `pub(super)` — that is,
visible inside `server::dashboard` only — so their visibility must widen by
one level to `pub(in crate::server)`. Note that `rust/src/server/auth.rs`
defines a second, private `html_escape`; the plan refers to the `format.rs`
one.

**Theme versus branding.** `rust/src/server/dashboard/theme.rs` selects one of
about fifty hardcoded themes from `[dashboard].theme` and generates
`/static/theme.css`. `[dashboard].themes_dir` is documented as a deprecated,
inert key. Neither is a branding surface an operator can point at their own
logo.

**`dashboard.public` means something else.** `DashboardConfig` (around line
477) carries `enabled` (default `true`) and `public` (default `true`). Those
govern legacy shared-key and unauthenticated admin-dashboard access
(`requires_auth` and `public_dashboard_api_path` consume them, and both keys
are `RestartRequired` in `config_reload_policy.rs`). Overloading either one
for a marketing surface would tie an admin exposure decision to a public page
and is forbidden here.

**Reload and census machinery.** `rust/src/config_reload_policy.rs` holds
`FIELD_DISPOSITIONS` (exact paths, sorted), `DYNAMIC_RULES`, and a prefix table
in `disposition_for` whose default is `RestartRequired`.
`collect_schema_paths` emits a leaf path for every scalar, every array, and
every `Value::Null`, and collapses only the prefixes in `SCHEMA_COLLAPSE`
(`accounts`, `providers`, `proxies`, `transcoder`, `tools`, `model_routers`,
and the `model_*` groups). `rust/tests/runtime_lifecycle_r005.rs:82` asserts
`field_dispositions()` has exactly 160 rows (64 live, 96 restart) and `:114`
asserts `schema_paths()` equals the same oracle, read from
`tests/fixtures/runtime/compatibility-observations.json` at
`config_policy.field_dispositions`. A new `public_site` section is not
collapsed, so each of its leaves adds one row to **both** the Rust table and
the fixture, in the same sorted position.

**Guards that will notice.**
`tests/tooling/test_architecture_census.py` requires every top-level
`rust/src/*.rs` module to be named in the `AGENTS.md` Layout.
`tests/tooling/test_deployment_profile_vocabulary.py` allows the profile
literals `local`, `public-invited`, and `public-paid` only in
`rust/src/deployment.rs`, including inside comments.
`rust/assets/runtime-manifest.json` tracks `rust/config.example.toml` (source
`rust/config.example.toml`) and `rust/assets/dashboard/manifest.json`, and the
dashboard's own manifest hashes each of its static files, so an edit to the
example config re-locks the runtime manifest. `scripts/dashboard_parity/on_prem.py`
pins `ADMIN_PAGES` and `MEMBER_PAGES` for the browser parity gate; public
pages are not admin or member pages and must not join that matrix.

- Known gap: no unauthenticated HTML surface exists other than `/login` and
  the embedded static files, and no operator-supplied asset is read at
  runtime anywhere in the tree.

## 4. Invariants that must not regress

- `local` mounts no public route and no public asset: `GET /site` and
  `GET /site/static/logo/<digest>` are 404, exactly as any unknown path is
  today, even when `[public_site]` is fully configured.
- Every public response is unauthenticated, sets no cookie, carries no CSRF
  token, and contains no admin data, session state, operator secret, account
  name, model list, or usage figure.
- The public surface never enters `is_unconditionally_public` (profile-blind)
  and never relies on `requires_auth` returning `false` for unknown paths.
  Two gates are required: the router mount and a state-aware early return in
  `authenticate` placed before the `access_state` read.
- Admin rendering, the admin route table, the admin asset set, and the
  dashboard parity matrix are unchanged.
- `dashboard.enabled`, `dashboard.public`, `dashboard.theme`, and
  `dashboard.themes_dir` are not reused, reinterpreted, or revived.
- Profile posture is decided only in `rust/src/deployment.rs`. No new module
  repeats a profile literal; the check is `is_operator_public()`.
- Embedded defaults are complete. A missing, oversized, misnamed, or
  malformed operator asset still yields a fully rendered page.
- An operator-supplied asset is untrusted input: bounded size, bare file name
  only, allowlisted media types, and served with `nosniff` plus a
  `default-src 'none'` content security policy so a hostile SVG cannot
  execute as a document.
- Every `public_site.*` leaf has an explicit `RestartRequired` row, because
  the branding snapshot is a published-generation fact.
- No migration, no schema change, no new writer, no second SQLite gate, no
  change to admission, streaming, or settlement.

## 5. Scope

### In scope

- A `[public_site]` configuration section with nine scalars and no on/off
  switch: the profile is the switch.
- A brandable snapshot resolved once per generation: name, tagline, intro,
  pricing copy, two palette colors, two legal links, and two optional image
  assets (logo, favicon).
- A `/site` route group: landing, pricing, and digest-qualified static assets.
- An embedded stylesheet and a public page shell that does not use the admin
  layout.
- A state-aware unauthenticated path in `authenticate`, and a profile-gated
  mount in `build_router`.
- Reload classification rows, documentation, and guards.

### Explicitly out of scope

- Registration, email verification, and abuse budgets (M006). The landing
  page links to `/login` and reserves a link target for `/site/register`.
- Rendering live plans or prices from M003 data. `/site/pricing` renders
  operator copy only; a later milestone may add live plans.
- Arbitrary templating, operator HTML, markdown rendering, CSS uploads, or a
  content management system.
- Localization and right-to-left layout.
- TLS, ingress, ACME, CDN, or abuse filtering — operator-owned at the edge
  (ADR-0013 decision 6).
- Any change to the admin dashboard, its theme system, or its assets.
- Making an operator-public profile startable.

## 6. Required production changes

**Configuration (`rust/src/config.rs`).** Add
`#[derive(Debug, Clone, Deserialize, Serialize)] #[serde(deny_unknown_fields,
default)] pub struct PublicSiteConfig` with `Default`, and
`pub public_site: PublicSiteConfig` as the second `Config` field (after
`deployment`). Leaves, all `RestartRequired` for reload:

| Leaf | Type | Default | Contract |
|---|---|---|---|
| `assets_dir` | `Option<String>` | `None` | Optional directory of operator images. Never read under `local`. |
| `brand_name` | `String` | `""` | Displayed product name; empty uses the embedded name. At most 120 characters. |
| `tagline` | `String` | `""` | One line under the name. At most 200 characters. |
| `intro` | `String` | `""` | Landing paragraph. At most 2,000 characters. |
| `pricing_copy` | `String` | `""` | Body of the pricing page. At most 4,000 characters. |
| `primary_color` | `String` | `""` | Empty or `#rrggbb`. |
| `accent_color` | `String` | `""` | Empty or `#rrggbb`. |
| `terms_url` | `String` | `""` | Empty or an absolute `http`/`https` URL. |
| `privacy_url` | `String` | `""` | Empty or an absolute `http`/`https` URL. |

`Config::validate` gains a pure `validate_public_site` rule set: each color is
empty or exactly `#` plus six hex digits; each URL is empty or parses as an
absolute `http`/`https` URL (so `javascript:` and a bare relative path are
rejected); each text field respects its bound; `assets_dir` if present is
non-empty after trimming. No filesystem access in validation — the directory
is checked at generation build, where IO already happens.

**Branding snapshot (`rust/src/public_site.rs`, new module).**

- `pub struct BrandAsset { pub bytes: Arc<[u8]>, pub media_type: &'static str,
  pub digest: String }`, where `digest` is the first eight hex characters of
  the sha256 of the bytes.
- `pub struct PublicSiteBranding` holding the resolved name, tagline, intro,
  pricing copy, the two colors, the two optional links, `logo:
  Option<BrandAsset>`, `favicon: Option<BrandAsset>`, a `digest: String` over
  the whole resolved snapshot, and `diagnostics: Vec<String>`.
- `pub fn resolve(config: &Config, profile: DeploymentProfile) ->
  Result<PublicSiteBranding, PublicSiteError>`. For `Local` it returns
  `default_for(config)` **without touching the filesystem**. For an
  operator-public profile it starts from `default_for(config)` and, when
  `assets_dir` is set, applies the operator images.
- `pub fn default_for(config: &Config) -> PublicSiteBranding`, infallible and
  IO-free: it substitutes the embedded name, colors, and copy for every empty
  field.
- `pub const SITE_CSS: &str`, the embedded stylesheet, and
  `pub fn render_shell(&self, title: &str, body: &str) -> String`.
- Asset rules: only the bare names `logo` and `favicon` with an extension
  from `svg`, `png`, `jpg`, `jpeg`, `webp`, or `ico`; a name containing a
  path separator, `..`, or a leading dot is refused; a regular file larger
  than 512 KiB is refused; the media type comes from the extension
  (`image/svg+xml`, `image/png`, `image/jpeg`, `image/webp`,
  `image/x-icon`).
- Failure policy, stated as the rule an implementer must not blur:
  an **inability to honor an operator declaration** — `assets_dir` set but
  missing, not a directory, or not listable — is `PublicSiteError` and fails
  generation build. A **malformed optional value inside it** — a file that is
  too large, has a refused name or extension, or cannot be read — falls back
  to the embedded default for that slot and appends one secret-free diagnostic
  naming the slot and the reason, bounded to 64 echoed bytes.
- Why the fallback is not a "starts degraded" violation: that rule governs
  the profile's declared *prerequisites*, whose absence would produce a
  half-configured or unsafe exposure. A logo is not a prerequisite, the
  fallback is a complete and correct rendering, and it can neither grant
  access nor weaken a control. Everything that decides who may reach the
  instance stays fail-closed.

**Generation.** `RuntimeGeneration` gains
`public_site: Arc<PublicSiteBranding>` with a
`pub fn public_site(&self) -> &Arc<PublicSiteBranding>` accessor. The factory
resolves it immediately after `config.deployment.resolve()?` and before any
candidate resource is constructed, mapping `PublicSiteError` into a typed
`GenerationBuildError` variant. `RuntimeGeneration::from_inference` gains an
`Arc<PublicSiteBranding>` parameter instead of resolving internally, so there
is exactly one resolution implementation; its two call sites
(`rust/src/server/mod.rs` around lines 871 and 1279) pass a snapshot, and
`serve_listener_with_inference` resolves with `?` because it already returns
`Result`. `AppState::from_inference`, which is infallible and exists for
embedding and tests, uses `PublicSiteBranding::default_for(&config)` and does
not read operator files.

**Server wiring.**

- `ServerState` gains `deployment_profile: DeploymentProfile`, set in
  `from_config` from `config.deployment_profile()`. Justification, which the
  code comment must carry: `deployment.profile` is `RestartRequired`, so the
  configuration that builds the router and the published generation cannot
  diverge without a restart; reading the profile here is not a second
  authority, it is the same validated value the generation was built from.
  Update the four production literals and the five test literals.
- `build_router` gains `let public_site =
  state.server.deployment_profile.is_operator_public();` and, mirroring the
  dashboard group, mounts `/site`, `/site/pricing`,
  `/site/static/logo/{digest}`, and `/site/static/favicon/{digest}` only when
  it is true.
- `rust/src/server/middleware.rs::authenticate` gains, after the
  `is_unconditionally_public` early return and **before** the `access_state`
  read: `if state.server.deployment_profile.is_operator_public() &&
  is_public_site_path(&path) { return next.run(request).await; }`. Add
  `is_public_site_path` beside `is_inference_path`. Do not add `/site` to
  `is_unconditionally_public`.
- `rust/src/server/public_site.rs` (new, inside `server/`) holds the four
  handlers, the page renderers, and the asset response. HTML uses
  `html_response`. Assets use a new
  `branded_asset_response(asset) -> Response` that sets the media type,
  `cache-control: public, max-age=31536000, immutable`,
  `x-content-type-options: nosniff`, and
  `content-security-policy: default-src 'none'`. A digest that is not the
  current one, or a slot with no asset, is `StatusCode::NOT_FOUND`.
- Widening: change `html_escape` — and `query_component` only if the public
  renderer needs it — in `rust/src/server/dashboard/format.rs` from
  `pub(super)` to `pub(in crate::server)`. Do not touch the private
  `html_escape` in `rust/src/server/auth.rs`, and do not change any other
  admin module.

**Page content.** The landing page renders the brand name, the tagline, the
intro, the logo when present, a primary link to `/login`, an inert
`/site/register` link target reserved for M006 (omit the link until that route
exists), and the configured legal links when set. The pricing page renders
`pricing_copy` and nothing from any durable table. Both pages reference
`/site/static/logo/{digest}` and `/site/static/favicon/{digest}` with the
current snapshot digest, so a stale URL cannot serve another generation's
bytes.

**Reload classification (`rust/src/config_reload_policy.rs`).** Add nine exact
rows, all `RestartRequired`, in sorted position — between the `providers.*`
rows and the `readiness_probe.*` rows. No prefix rule and no new key list.

**Operator diagnostics (`rust/src/runtime.rs::check_config`).** Print one
additional line after the deployment-profile line: the resolved public-site
mode and, when an operator-public profile is selected, whether operator assets
were applied or the embedded defaults were used. Never print a filesystem path
verbatim beyond its bounded echo.

## 7. Ordered work packages

### Work package A — Configuration section and validation

Intent: the section exists, parses strictly, and validates purely.

Required changes: `PublicSiteConfig`, the second `Config` field, `Default`,
`validate_public_site`, and the commented example block plus runtime-manifest
re-lock.

Acceptance evidence: parse and validation tests for every leaf, the color
grammar, the URL grammar, the length bounds, and `deny_unknown_fields`.

### Work package B — Branding snapshot and asset rules

Intent: one resolver turns configuration plus optional files into an immutable
snapshot or a typed error.

Required changes: `rust/src/public_site.rs` with `resolve`, `default_for`,
`BrandAsset`, the digest, the name and size rules, the diagnostics, and
`SITE_CSS`.

Acceptance evidence: unit tests for the default path, the applied path, every
refusal, the fallback, and the bounded echo.

### Work package C — Generation plumbing

Intent: the snapshot is a published-generation fact.

Required changes: the `RuntimeGeneration` field and accessor, the factory
resolution and typed error, the `from_inference` parameter and its call sites,
and `AppState::from_inference`.

Acceptance evidence: a factory test that a malformed declaration fails the
candidate before resources exist, and one that a published generation exposes
the snapshot it was built with.

### Work package D — Routes, handlers, and the auth path

Intent: the pages exist under an operator-public profile and nowhere else.

Required changes: `ServerState.deployment_profile`, the conditional mount,
`is_public_site_path`, the `authenticate` early return, the four handlers, the
renderers, and the visibility widening.

Acceptance evidence: the router tests in §10, including the managed-mode
unauthenticated case and the `local` 404 cases.

### Work package E — Reload classification and census

Intent: the snapshot cannot change under a running generation, and the
projection stays complete.

Required changes: nine `FIELD_DISPOSITIONS` rows, nine
`tests/fixtures/runtime/compatibility-observations.json` rows in the same
order, and the counts 169 total / 64 live / 105 restart.

Acceptance evidence: `exact_r001_field_dispositions_are_ported` and
`serialized_schema_projection_is_the_coverage_guard` green, and
`disposition_for("dashboard.themes_dir")` still `Live`.

### Work package F — Operator diagnostics

Intent: an operator can tell whether their branding was applied.

Required changes: the `check-config` line.

Acceptance evidence: a binary-spawn `check-config` test.

### Work package G — Documentation and guards

Intent: the surface is documented and cannot silently widen.

Required changes: `docs/deployment.md`, `AGENTS.md` Layout entry for
`public_site.rs`, `architecture/overview.md` review index,
`CHANGELOG.md`, and `tests/tooling/test_public_site_surface.py`.

Acceptance evidence: the new guard fails when `/site` is added to
`is_unconditionally_public`, when the mount stops being profile-gated, and
when the nine rows disappear.

## 8. Failure, cancellation, restart, contention semantics

- **Startup.** Under an operator-public profile, an `assets_dir` that cannot
  be honored fails generation build with a typed, bounded, secret-free error.
  A malformed individual asset does not fail: it degrades that slot to the
  embedded default and records a diagnostic, so the operator gets a working
  page and a named defect.
- **`local`.** `resolve` returns `default_for` without a single filesystem
  call, the routes are not mounted, and no `/site` response can exist.
- **Restart.** Every `public_site.*` change is `RestartRequired`; a running
  generation keeps its snapshot and its digest. A new generation publishes a
  new snapshot atomically with itself.
- **Stale digest.** A request for a digest that is not the active
  generation's is 404, never a different generation's bytes and never a
  fallback to the default logo. A browser holding an old page therefore
  re-renders rather than showing another instance's branding.
- **Contention.** None added. The snapshot is immutable and shared by `Arc`;
  no lock, no writer, no SQLite access, and no generation lease is taken by a
  public request.
- **Cancellation.** A public request has no body, no admission, no
  reservation, and no settlement row. Client disconnect cancels nothing.
- **Restart reconciliation.** Unchanged; the public surface owns no pending
  state.

## 9. Compatibility and migration

- No migration; schema head stays v70.
- `[public_site]` is optional and defaults are inert, so every existing
  configuration loads unchanged. Because `Config` uses
  `deny_unknown_fields`, the section must exist in the struct before the
  example file mentions it.
- No existing route changes. `/site` and `/site/static/*` collide with
  nothing (the embedded assets live under `/static/`), and no catch-all route
  exists outside `/models/{*model_id}`.
- `ServerState` gains a field and `RuntimeGeneration::from_inference` gains a
  parameter. Both produce compile errors at every construction site, which is
  the intended migration guide; the plan lists those sites so the change is
  not discovered piecemeal.
- No HTTP, DTO, or protocol change to any existing surface. `/v1/models` is
  untouched.
- Removal criteria: none. If a later milestone adds registration, it extends
  this router group and this snapshot; nothing here is rolled back.

## 10. Required tests

New target `rust/tests/public_site.rs` (serial):

- mount gating: a `local` `AppState` returns 404 for `/site`, `/site/pricing`,
  `/site/static/logo/<digest>`, and `/site/static/favicon/<digest>`, with
  `[public_site]` fully populated; an operator-public `AppState` returns 200
  for `/site` and `/site/pricing`.
- authentication: with an operator-public state in managed mode and no
  cookie, `/site` is still 200 — the assertion that proves the early return
  is placed before the `access_state` read; and `/` is still refused, proving
  the early return is path-scoped.
- payload: `/site` is `text/html; charset=utf-8`, carries
  `content-security-policy: frame-ancestors 'none'; base-uri 'none';
  form-action 'self'`, sets no cookie, and its body contains none of
  `/api/stats`, `/admin/`, `dashboard_navigation_markup`'s navigation, an
  account name, or the sentinel secret planted in the fixture.
- escaping: a brand name and intro containing `<script>` and `"` render
  escaped.
- assets: the current digest returns 200 with the allowlisted media type,
  `public, max-age=31536000, immutable`, `nosniff`, and
  `default-src 'none'`; a stale digest returns 404; an absent logo renders
  the page without an image and 404s the logo route.
- resolver: `local` with an unreadable `assets_dir` resolves successfully
  because nothing is read; an operator-public profile with an unreadable
  directory returns a typed error whose message is bounded and carries no
  file contents; an oversized file, a refused extension, and a name
  containing `../` each fall back with one diagnostic.
- configuration: `#1a2b3c` accepted; `red`, `#12345`, and `#gggggg` rejected;
  an empty URL accepted; `https://example.test/terms` accepted;
  `javascript:alert(1)` and `terms` rejected; each text bound enforced.
- reload: the nine rows are `RestartRequired`; the totals are 169/64/105;
  `dashboard.themes_dir` and `accounts.<provider>/<account>.enabled` are
  unchanged.

Extended targets:

- `rust/tests/runtime_lifecycle_r005.rs`: the census counts move to
  169/64/105 and the schema projection matches the extended fixture.
- `rust/tests/build_manifest.rs`: unchanged counts, re-run after the manifest
  re-lock.
- `rust/tests/on_prem_admin_ui.rs` and the dashboard parity matrix: unchanged;
  the public pages are deliberately outside the admin and member page sets.
- `tests/tooling/test_public_site_surface.py` (new): `/site` is absent from
  `is_unconditionally_public`; the mount is profile-gated; the nine
  `public_site.*` rows exist; no profile literal appears in
  `rust/src/public_site.rs` or `rust/src/server/public_site.rs`.
- `tests/tooling/test_architecture_census.py` and
  `test_deployment_profile_vocabulary.py`: still green.

Contention, cancellation, restart-recovery, and migration tests are not
required: the surface is read-only, snapshot-based, and stores nothing. If an
implementation finds itself needing any of them, that is a scope violation
under §14.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --test public_site --test runtime_lifecycle_r005 --test build_manifest --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `docs/deployment.md`: a new `## Public site` section under the deployment
  profile material — what the profile serves, every `[public_site]` key, the
  asset directory contract and its allowlist, the fallback rule, the fact that
  the operator owns the apex and TLS at the edge (including how to present
  `/site` at the apex behind their proxy), and that `local` serves none of it.
- `rust/config.example.toml`: a commented `[public_site]` block with every key
  and its bound, plus the runtime-manifest re-lock.
- `AGENTS.md`: `public_site.rs` in the Layout, and one bullet in
  `## Conventions agents miss` recording that the public surface is
  profile-gated at mount time and again in `authenticate`, and that operator
  assets are untrusted input.
- `architecture/overview.md`: module-map and review-index entry for the new
  module and the `/site` route group.
- `CHANGELOG.md`: one `Added` entry.
- `docs/model-limits.md` and the budget documents are unaffected.

## 13. Acceptance criteria

- A `local` instance serves no `/site` path and no `/site` asset, with or
  without a populated `[public_site]` section.
- An operator-public instance serves a landing page and a pricing page from
  immutable generation data, unauthenticated, cookie-free, and free of admin
  data.
- The landing page links to sign-in and carries the operator's name, colors,
  copy, and legal links when configured, and a complete embedded default
  otherwise.
- A malformed optional asset yields the embedded default for that slot with
  one secret-free diagnostic; an unusable declared `assets_dir` fails
  generation build with a typed error.
- A stale asset digest is 404, never another generation's bytes.
- Every `public_site.*` leaf is `RestartRequired`, the projection census is
  169/64/105, and no admin leaf's disposition changed.
- Admin routes, rendering, assets, and the parity matrix are byte-identical to
  baseline.

## 14. Stop conditions

Stop and report rather than improvise when:

- serving the public site at `/` is required. That re-roots the admin
  dashboard and every admin link, is a different decision, and is not
  authorized by this plan; the operator's edge proxy can present `/site` at
  the apex without an EggPool change.
- operator HTML, markdown, CSS uploads, or arbitrary templating is requested.
  That is a CMS and an injection surface, and it is out of scope.
- a third-party asset pipeline, npm dependency, or build-time bundler is
  proposed for the stylesheet.
- hot-reloading branding without a restart is requested. That is a different
  reload classification and needs its own decision.
- localization or right-to-left layout is requested.
- a public page needs live plan, price, or usage data from a durable table.
- the work expands into registration, email, billing, ingress, or making an
  operator-public profile startable.
- widening `html_escape` is not enough and a second escaping helper appears
  to be needed; that is a signal the public renderer is reusing admin
  structure it should not.

## 15. Closure evidence required

The closure record `plans/closure/public-deployment/005-status.md` must
contain:

- focused and full-suite command transcripts, including the serial-suite
  target count;
- the `local` 404 transcripts and the operator-public 200 transcripts, naming
  the test that asserts each;
- the managed-mode unauthenticated `/site` 200 case, with the assertion that
  the early return precedes the `access_state` read;
- one rendered landing page with a configured brand, shown to contain no
  admin data and to escape injected markup;
- the resolver transcripts for the unreadable directory, the oversized file,
  the refused extension, and the traversal name;
- the census numbers 169/64/105 as read from the running test, not from the
  source;
- a paragraph stating which behavior this milestone does **not** claim: an
  end-to-end run under a started operator-public profile, which is gated by
  `Unimplemented` until a later milestone.

## 16. Handoff notes

- Baseline and change sets: `3ac4f8b8` plus the uncommitted M001/M002 work.
  A separate uncommitted routing-policy and request-admission change set also
  lives in this worktree; it is not yours. Do not commit or push.
- Rust tests run serial (`--test-threads=1`); strict Clippy `-D warnings` has
  no allowlist.
- Two new files and one shared helper change are the whole file-level
  surface: `rust/src/public_site.rs`, `rust/src/server/public_site.rs`, and
  the `html_escape` visibility widening. Everything else is an edit to an
  existing file named in §6.
- `rust/config.example.toml` is tracked in
  `rust/assets/runtime-manifest.json`; re-lock the manifest in the same work
  package or `build_manifest` fails.
- `tests/fixtures/runtime/compatibility-observations.json` is a
  hand-maintained oracle. The nine rows must sit in the same sorted order as
  the Rust table, or `exact_r001_field_dispositions_are_ported` fails on
  order rather than on content.
- Do not add `/site` to `is_unconditionally_public` as a shortcut. It is
  profile-blind, and the resulting instance would serve the public site under
  `local`.
- Do not reuse `render_dashboard_layout`, `standalone_page`,
  `dashboard_navigation_markup`, or `member_navigation_markup`. They hardcode
  the admin brand and navigation and would place admin links on a public page.
- Profile literals may appear only in `rust/src/deployment.rs`,
  `tests/tooling/test_deployment_profile_vocabulary.py` enforces it even in
  comments; use `is_operator_public()`.
- The retired rolling-window labels are rejected by another guard; keep the
  new documentation and copy free of them.
