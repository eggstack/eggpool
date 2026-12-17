# Public Deployment Milestone 15 — Console-Editable Public Site, Public Stats, and Signup Continuity

Status: implemented

Repository baseline: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus the
uncommitted M012 and M014 change set on branch
`feat/routing-exposure-provider-family-correction`.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-15--console-editable-public-site-and-public-stats`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (accepted; this plan implements it as written)

Primary class: capability

## 1. Objective

An operator running an operator-public instance edits every public page, the
branding, the public stats switch, and the public plan listing from the console
with no restart; anonymous visitors get a stats page, a pricing page, and
informational pages that name models and latency but never a provider, an
account, or a cost; and the signup flow renders the same product as the site it
belongs to.

## 2. Why this milestone is ready

M005 (public site surface) and M006 (self-service registration) are closed, so
the profile gate, the branding snapshot, the stored-override pattern, the
sessionless CSRF cookie, and the per-peer throttle all exist. M003 (plans) is
closed, so a plan row with display price and interval exists to list. ADR-0017
is accepted, so the content store, the fixed page vocabulary, the stats
disclosure boundary, the default-off switch, the plan listing flag, and the
signup restyle are settled. No hard dependency is open. M011 (free model
admission) and M013 (invitation provisioning) are soft: neither changes a fact
this plan reads.

## 3. Current implementation evidence

- `rust/src/public_site.rs` resolves `PublicSiteBranding` from
  `config.public_site`, reads at most two operator assets, and publishes one
  digest-bound snapshot; `rust/src/runtime_lifecycle/generation.rs` carries it
  and `rust/src/server/public_site.rs` renders `/site` and `/site/pricing`
  from it with no SQLite read.
- `rust/src/config.rs` validates the nine `[public_site]` leaves;
  `rust/src/config_reload_policy.rs` classifies all nine as restart-required,
  and `tests/tooling/test_public_site_surface.py` pins that set.
- `rust/src/registration.rs` reads `policy_state.registration_verification_required`
  per request and writes it with an audit row in one transaction; the M006
  pattern this plan reuses.
- `rust/src/db/repositories.rs` defines `DashboardSummary` (including
  `total_providers`), `DashboardModelRow` (including `provider_id`), and
  `DashboardLatencyPercentileRow` partitioned by provider and then by
  `(provider_id, model_id)`. `dashboard_summary_basic` aggregates the whole
  selected period and runs percentile subqueries. No public-safe projection and
  no dashboard read cache exist.
- `rust/src/commercial_plan.rs` lists every stored plan; `commercial_plans`
  (`rust/assets/db/migrations/0071_commercial_plans.sql`) has no public listing
  column and no currency.
- `rust/src/server/registration.rs` renders every signup page through
  `auth::session_document`, which loads `/static/dashboard.css` and
  `/static/theme.css`.
- `rust/src/server/middleware.rs::is_public_site_path` lists the two pages,
  two asset prefixes, and five registration literals exactly;
  `tests/tooling/test_registration_surface.py` classifies every other
  `/site` path as a registration path, and
  `tests/tooling/test_architecture_census.py` requires every registered route
  to appear in the `architecture/overview.md` topology paragraph.
- The highest migration is `0078`; `rust/src/db/migrations.rs`,
  `rust/tests/build_manifest.rs`, and `rust/tests/database_compatibility.rs`
  pin the count at 78.

## 4. Invariants that must not regress

- `local` is unchanged: no public route is mounted, no public site row is read,
  and no asset directory is touched.
- The public site stays out of `is_unconditionally_public` and stays behind the
  operator-public profile check, before the access-state read.
- The nine `[public_site]` configuration leaves stay restart-required, and no
  configuration leaf is added.
- Registration keeps its sessionless double-submit token, its deny-at-capacity
  per-peer throttle, its indistinguishable resend and recovery responses, its
  digest-only single-use tokens, and its reserved audit actor.
- No credential, prompt, raw body, cache key, payment instrument, or provider
  payload enters a row, a log, a diagnostic, or a public page.
- A charge still derives only from a settlement record; a plan price stays
  display metadata.
- Migrations stay append-only; v1–v78 are not edited.

## 5. Scope

### In scope

- One additive migration: `public_site_state`, `public_site_pages`, and
  `commercial_plans.listed_publicly`.
- A content module owning the fixed page vocabulary, the field bounds, the
  defaults, the stored-override resolution, and the store read and write API.
- A public stats projection, its process-local TTL cache with single-flight
  refresh, and a per-IP read budget.
- Seven new public pages plus the restyled home and pricing pages, one embedded
  stylesheet, and the signup restyle onto the public shell.
- A console editor at `/admin/site` with its write routes, and a plan listing
  toggle on the existing plans page.
- Guards, tests, and documentation.

### Explicitly out of scope

- Operator-authored or operator-deletable pages, markdown, raw HTML, and any
  image slot beyond the existing logo and favicon.
- A caller-selected stats period, historical charts, and any per-provider or
  per-account public figure.
- Cost, revenue, byte, error-text, or request-identity figures on any public
  page.
- A CLI command for public site content.
- An HTTP-triggered generation rebuild or rehash.
- Changes to `/login`, the member surfaces, or the admin dashboard pages
  beyond the new editor and the plan listing toggle.

## 6. Required production changes

### Storage

Migration `0079_public_site_content.sql` creates `public_site_state` (a
singleton carrying the stats switch, the currency label, and the nullable
branding overrides, each bounded and grammar-checked in SQL), seeds its row, and
creates `public_site_pages` with one row per fixed slug. It adds
`listed_publicly` to `commercial_plans` with a default of 0. Both locks
(`rust/assets/db/migrations/checksums.json`,
`rust/assets/runtime-manifest.json`) are re-locked together, and every pinned
count moves to 79.

### Content model

A new module owns `PublicSiteState`, `PublicSitePage`, the slug vocabulary,
the per-field bounds, the embedded defaults, and the resolution that overlays a
stored override on the generation's branding snapshot. It reads and writes
through the existing `Database` gate and writes `user_admin_audit` rows in
the same transaction as a mutation.

### Public stats

A new repository query computes the fixed-window projection with no provider,
account, cost, byte, error-text, or identity column. A process-local single-slot
cache with a TTL and a single-flight refresh holds the result. A bounded per-IP
read budget denies at capacity.

### Public surface

Seven routes are added (`/site/stats`, `/site/about`, `/site/faq`,
`/site/terms`, `/site/privacy`, `/site/quickstart`, and the restyled
`/site` and `/site/pricing`), each an exact literal in
`is_public_site_path`. One embedded stylesheet renders the whole surface,
including the signup pages.

### Administrator surface

`/admin/site` renders the branding form, the stats switch, and one editor per
page. Its write routes are CSRF-checked, administrator-fenced, audited, and
redirect. The plans page gains a listing toggle.

## 7. Ordered work packages

### Work package A — Storage and the content module

Intent: the operator's edits have a durable, bounded, validated home before any
surface reads them.

Required changes: the migration and both locks; the pinned counts in
`rust/src/db/migrations.rs`, `rust/tests/build_manifest.rs`, and
`rust/tests/database_compatibility.rs`; the content module with its vocabulary,
bounds, defaults, and store API.

Acceptance evidence: a fresh database migrates to 79 and the pinned-count tests
pass; a field above its bound, a malformed color, and a malformed URL are
refused in Rust and by the SQL CHECK; an absent override resolves to the
configured baseline and then the embedded default.

### Work package B — Public stats projection, cache, and read budget

Intent: an anonymous stats page costs one bounded query per TTL, not one per
request, and cannot return an operator-identifying fact.

Required changes: the projection query and its row types; the cache and its
single-flight refresh; the read budget; the default-off switch read.

Acceptance evidence: the projection's SQL selects no provider, account, cost,
byte, error-text, or identity column; concurrent readers on a cold cache cause
one query; the budget answers `429` at capacity without evicting a live bucket;
the switch off runs no query.

### Work package C — Public pages and the stylesheet

Intent: the public surface is one coherent, legible product.

Required changes: the route mounts and the predicate literals; the page
renderers; the embedded stylesheet; the pricing page reading listed plans; the
stats page reading the cached projection; the home page reading the stored
intro, tagline, and call-to-action copy.

Acceptance evidence: every page renders unauthenticated under an
operator-public profile and 404s under `local`; stored markup is escaped in
every page; an unlisted plan never appears; the stats page shows totals and
per-model latency and no provider or account name; the page set stays readable
at a 320-pixel viewport and honours `prefers-color-scheme`.

### Work package D — Signup continuity

Intent: a visitor moving from the site into signup sees the same product.

Required changes: the registration page renderer adopts the public shell and
branding; `session_document` stays the shell for `/login` and the other
session documents.

Acceptance evidence: every registration page renders the public shell; a missing
or mismatched form token is still refused; the throttle still denies at capacity;
resend and recovery still answer identically for a known and an unknown address;
no registration path enters `is_unconditionally_public`.

### Work package E — Console editor and plan listing

Intent: the operator edits the site where they already work.

Required changes: `/admin/site` and its write routes; the navigation entry;
the plans-page listing toggle and its write route; audit rows for every write.

Acceptance evidence: a non-administrator and a request without a valid session
token are refused and write no row; a valid write is audited, redirects, and is
visible on the next public render with no restart; a plan toggled to listed
appears publicly and a plan toggled back disappears.

### Work package F — Guards, tests, and documentation

Intent: the new surface cannot silently widen.

Required changes: the non-registration set in
`tests/tooling/test_registration_surface.py`; the route topology and schema
version in `architecture/overview.md`; a new tooling guard for the public stats
projection and the default-off switch; Rust integration coverage; operator
documentation and the changelog.

Acceptance evidence: the full tooling suite passes; the new guard fails when the
projection selects a forbidden column or when the switch default changes; the
focused and workspace Rust suites pass.

## 8. Failure, cancellation, restart, contention semantics

A content read that fails leaves the page rendering the generation baseline
rather than failing the request, and never renders a partial override. A stats
read that fails renders the page without figures and says so, and a cache entry
that cannot be refreshed serves nothing rather than a stale figure presented as
current. Concurrent console writes to the same page are last-writer-wins on the
stored row, and each write carries its own audit row. A restart loses only the
in-process stats cache; the content store and the listing flag are durable. The
cache refresh is single-flight so a burst cannot multiply the aggregate. The
read budget denies at capacity rather than evicting, so a flood cannot displace
a live bucket.

## 9. Compatibility and migration

One additive migration; no table rebuild, no data rewrite, and no configuration
change. An existing operator-public instance keeps its current branding and
copy until an override is written. A `local` instance mounts nothing new. The
plan listing flag defaults to hidden, so an existing plan is not published by
the upgrade. No reload-policy row is added, so
`config_reload_policy::classify_transition` is unchanged.

## 10. Required tests

- `rust/tests/public_site.rs`: every new page under both profiles; stored
  override and inherited baseline; escaping; the stats switch off; the plan
  listing flag; the read budget at capacity; the cache single-flight.
- A new `rust/tests/public_site_content.rs` or an extension of the existing
  target: field bounds, color and URL grammars, the fixed slug vocabulary, and
  audit rows for every console write.
- `rust/tests/on_prem_admin_ui.rs`: the console editor's refusal paths, its
  redirect, and its audit row; a non-administrator refused on both the page and
  the write.
- `rust/tests/database_compatibility.rs`, `rust/tests/build_manifest.rs`, and
  `rust/src/db/migrations.rs`: the count moves to 79 and the checksum lock
  validates.
- A new `tests/tooling/test_public_stats_disclosure.py`: the projection selects
  no forbidden column, the switch defaults off, and the guard fails on a
  deliberate regression.
- `tests/tooling/test_registration_surface.py`, `test_public_site_surface.py`,
  `test_architecture_census.py`, and `test_persistence_current_docs.py` updated
  and passing.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site --test on_prem_admin_ui --test database_compatibility --test build_manifest -- --test-threads=1
uv sync --locked
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
```

## 12. Documentation updates

- `docs/deployment.md`: the console editor, the fixed page set and its bounds,
  the stats switch and what it discloses, the plan listing flag, and the
  currency label.
- `docs/api-reference.md`: the public `/site` route list.
- `architecture/overview.md`: the route topology and the current schema
  version.
- `architecture/deep-dive-on-prem-user-access.md` and
  `architecture/deep-dive-database.md`: the content store and the public stats
  projection.
- `plans/subsystems/persistence-roadmap.md`: the v1–v79 census.
- `AGENTS.md`: the layout line for the migration range.
- `CHANGELOG.md`: the milestone and the migration entry.
- `plans/registry.md` and the subsystem roadmap: status bookkeeping.

## 13. Acceptance criteria

- An administrator changes a page title, a page body, the brand name, the stats
  switch, and a plan's listing from the console, and the change is visible on
  the next public request with no restart.
- With the stats switch off, no statistics are rendered and no stats query runs.
- With the switch on, the stats page shows totals and per-model names and
  latency, and no provider, account, cost, byte, error-text, or request identity
  appears in the HTML.
- An unlisted plan never appears publicly; a listed plan appears with its name,
  description, price, and interval.
- Every public page is unauthenticated under an operator-public profile, 404
  under `local`, and carries no admin route, API path, or credential.
- Every signup page renders the public shell and every registration gate still
  refuses what it refused before.
- Every console write is CSRF-checked, administrator-fenced, audited, and
  redirecting; a refused write changes nothing.

## 14. Stop conditions

Stop and report rather than improvise when:

- The public stats projection cannot be expressed without selecting a provider,
  account, cost, or identity column.
- A page body cannot be rendered safely as escaped plain text.
- The registration restyle would require changing a registration gate, the CSRF
  cookie, the throttle, or a response's indistinguishability.
- A migration would have to rewrite an existing table or edit v1–v78.
- A new route would have to enter `is_unconditionally_public` or bypass the
  operator-public profile check.
- The console editor would have to write without the session CSRF check, the
  administrator fence, or an audit row.
- The frozen dashboard parity inventory proves to require a change this plan
  does not own.

## 15. Closure evidence required

- The commands in §11 with their results, labelled local or CI.
- Both profiles' behavior for every new route, including the unauthenticated
  early return and the 404 under `local`.
- The public stats projection's SQL and a rendered page showing totals and
  per-model latency with no forbidden value.
- The switch-off and switch-on renders, and the read-budget refusal.
- The cache single-flight result under concurrent readers.
- One console edit of each kind with its audit row and the next public render.
- The plan listing flag in both states.
- The signup renders with every gate still refusing.
- The migration at 79 with both locks validated.
- Explicit non-claims: no operator-authored pages, no markdown, no
  caller-selected period, no CLI command, and no HTTP-triggered rebuild.

## 16. Handoff notes

- Rust tests run serial (`--test-threads=1`). Strict Clippy is an invariant;
  no baseline allowlist.
- A new route must appear in three places or the tooling suite fails:
  `is_public_site_path`, the `architecture/overview.md` topology paragraph, and
  the non-registration set in `tests/tooling/test_registration_surface.py`.
- `tests/tooling/test_dashboard_parity_projection.py` pins a frozen oracle
  inventory of 14 page routes and 8 JSON routes. Confirm before adding a
  dashboard route that the inventory is oracle-side; if it is not, stop under
  §14.
- Do not add a configuration leaf: the content store is the editing surface, and
  a new leaf would require a reload-policy row and a change to the closed M005
  leaf set.
- Keep the stats projection's SQL free of forbidden columns rather than
  filtering at render time; the guard reads the SQL.
- The `local` profile must not read a public site row, an asset directory, or a
  stats query.
