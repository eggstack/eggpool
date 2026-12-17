# Public Deployment Milestone 015 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/015-console-editable-public-site-and-public-stats.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-15--console-editable-public-site-and-public-stats`

Decision record implemented as written:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (all ten clauses; clause 5 is the disclosure line this milestone's public
  stats page implements).

Repository baseline reviewed: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus
the uncommitted M012, M014, and M015 change set on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- No commit and no pull request. The whole change set is uncommitted at
  `941b5403`, and every command in section 4 ran locally (macOS arm64). No CI
  job ran for this change set.

## 1. Executive finding

An operator running an operator-public instance now edits the site's pages,
branding, statistics switch, and public plan listing from the console, with no
restart and no configuration edit. A visitor reads totals and per-model names
and latency, and learns no provider, no account, no cost, no byte count, no
error text, and no request identity. The signup flow renders the same product
as the site it belongs to.

The editing surface is a stored override, not a new configuration leaf: the
content lives in SQLite, a stored value wins, an absent value inherits the
configured baseline, and an empty configuration falls back to the embedded
default. That is the M006 registration-override pattern, and it keeps M005's
nine restart-required `[public_site]` leaves exactly as they were — no
reload-policy row was added, and `config_reload_policy::classify_transition`
is unchanged.

The disclosure is enforced in the projection's SQL rather than at render time.
The query selects no provider, account, cost, byte, error-text, or identity
column, groups by `model_id` alone, accepts no caller-supplied period, and is
bounded to 25 per-model rows. An anonymous read costs one bounded query per
60-second TTL, behind a per-peer read budget that denies at capacity rather
than evicting a live bucket.

One defect was found and fixed inside this change set, before publication: the
projection published the catalog's shared `__deprecated__` bucket as if it
were a model. Section 5 records it.

## 2. Requirement-to-evidence matrix

| Requirement (plan section 13) | Evidence | Result |
|---|---|---|
| An administrator changes a page title, a page body, the brand name, the stats switch, and a plan's listing from the console, and the change is visible on the next public request with no restart | Live instance on `127.0.0.1:11877`: `POST /admin/site/page` (slug `about`, title "About this deployment", body "We run Acme Inference Cloud for small teams.") answered 303, and the next `GET /site/about` rendered that title and body; `POST /admin/site/state` (brand "Acme Inference Cloud", currency "USD") answered 303 and the next `GET /site` rendered the new brand; `POST /admin/plans/listing` answered 303. No restart occurred between any write and the read. `rust/tests/public_site.rs`: `a_stored_page_edit_is_visible_on_the_next_public_request`, `a_stored_brand_override_is_visible_on_the_next_public_request` | pass |
| With the stats switch off, no statistics are rendered and no stats query runs | Live: `stats_enabled=0` → the page renders "Statistics are not published." with no metric label and no model name. The handler returns before the budget check and before the projection call (`rust/src/server/public_site.rs`, the switch branch precedes both). `rust/tests/public_site.rs`: `the_stats_page_publishes_nothing_while_the_switch_is_off` | pass |
| With the switch on, the stats page shows totals and per-model names and latency, and no provider, account, cost, byte, error-text, or request identity appears | Live page: metrics Requests 14, Successes 13, Errors 1, Input tokens 4000, Output tokens 2000, Average latency 10 ms, p50 TTFT 1 ms, p99 TTFT 60 ms, Tokens per second 15037.59, Distinct models 4; per-model rows `glm-5.3-flash`, `kimi-k3`, `longcat-2.0`, `deepseek-v4.1-flash`. The provider id, account name, error text, upstream request id, proxy request id, and the cost sentinel were all absent. `rust/tests/public_site.rs`: `the_stats_page_publishes_the_model_and_no_operator_identifying_fact`; `tests/tooling/test_public_stats_disclosure.py` reads the SQL itself | pass |
| An unlisted plan never appears publicly; a listed plan appears with its name, description, price, and interval | Live: after `listed=0`, "Visual Pro" appeared 0 times on `/site/pricing`; after `listed=1`, the row read `Visual Pro | Priority routing and a larger allowance. | 2.9 USD | month`. `rust/tests/public_site.rs`: `a_listed_plan_appears_publicly_and_an_unlisted_one_does_not` | pass |
| Every public page is unauthenticated under an operator-public profile, 404 under `local`, and carries no admin route, API path, or credential | Live operator-public instance: all eight page paths answered 200 without a credential. Live `local`-profile instance on `127.0.0.1:11878`: all eight page paths answered 404 for an authenticated request. The anonymous answer there is 401, because that instance's authentication middleware gates unknown paths before the router's 404 — a pre-existing M005 behaviour, not a page. `rust/tests/public_site.rs`: `an_operator_public_profile_serves_every_public_page`, `a_closed_profile_serves_no_public_page`, `a_closed_profile_serves_no_public_path` | pass |
| Every signup page renders the public shell and every registration gate still refuses what it refused before | Live: `GET /site/register` answered 200 with the `site-shell` container, the operator brand, and four inputs (username, email, password, csrf) plus a "Create account" button; the browser confirmed the same shell. A POST without a csrf field answered 422; a POST with a wrong csrf answered 403; a valid POST answered 303 and created one member. `rust/tests/public_site.rs`, `rust/tests/public_registration.rs`, and `tests/tooling/test_registration_surface.py` | pass |
| Every console write is CSRF-checked, administrator-fenced, audited, and redirecting; a refused write changes nothing | Live: every write answered 303 and produced exactly one `user_admin_audit` row (`public_site_state_update`, `public_site_page_update`, `plan_public_listing`, actor = the signed-in administrator). A write without a session token was refused. `rust/tests/on_prem_admin_ui.rs` covers the refusal, redirect, and audit paths | pass |

## 3. Production implementation evidence

Storage (migration v79,
`rust/assets/db/migrations/0079_public_site_content.sql`, SHA-256
`567b9fc9fae2af3d5cd47d45726308089eb48705f55f1d138abd37ea7ce6a4f5`):
`public_site_state` as its own singleton, carrying the stats switch, the
currency label, and the nullable branding overrides with their bounds and
grammars enforced in SQL; `public_site_pages` with one row per fixed slug;
the `public_site_state_revision_update` trigger; and the additive
`commercial_plans.listed_publicly INTEGER NOT NULL DEFAULT 0 CHECK (listed_publicly IN (0,1))`.
Both locks (`rust/assets/db/migrations/checksums.json`,
`rust/assets/runtime-manifest.json`) were re-locked together, and every
pinned count moved from 78 to 79 in `rust/src/db/migrations.rs`,
`rust/tests/build_manifest.rs`, and `rust/tests/database_compatibility.rs`.

`public_site_state` is deliberately its own singleton and not a
`policy_state` column, so a copy edit does not bump the policy revision that
admission snapshots read.

Runtime:

- `rust/src/public_site_content.rs` — the fixed eight-slug vocabulary, the
  per-field bounds, the embedded defaults, the stored-override resolution
  (`effective_page`, `effective_branding`), the store read and write API, and
  `plan_listing_flags`. Every mutation writes its `user_admin_audit` row in
  the same transaction as the content change.
- `rust/src/public_stats.rs` — the disclosure-safe projection types, the
  process-local single-slot 60-second cache with a single-flight refresh, and
  the bounded per-peer read budget (60 reads per peer per 60 seconds, 2,048
  buckets, deny at capacity without evicting a live bucket).
- `rust/src/db/repositories.rs` — `PUBLIC_STATS_TOTALS_SQL` and
  `PUBLIC_STATS_MODELS_SQL`, both on the fixed `datetime('now','-24 hours')`
  window, the per-model query grouped by `r.model_id` alone and bounded by
  `LIMIT 25`, and `UsageRollupRepository::public_stats()`.
- `rust/src/server/public_site.rs` — the ten page handlers, the shared shell,
  the stored-content fallbacks, the per-peer budget refusal with `429`, and
  `render_stats`.
- `rust/src/public_site.rs` — the embedded stylesheet extended for the
  metrics grid, the navigation bar, the table wrapper, and the narrow
  viewport and dark-mode rules. No inline script and no external font or CDN.
- `rust/src/server/registration.rs` — the signup pages moved onto the public
  shell. `/login` and the other session documents keep `auth::session_document`.
  The sessionless double-submit cookie, the deny-at-capacity throttle, the
  digest-only single-use token, the indistinguishable resend and recovery
  responses, and the reserved audit actor are unchanged.
- `rust/src/server/dashboard/site.rs` — `/admin/site` and its three write
  routes, each CSRF-checked, administrator-fenced, audited, and redirecting;
  and the plan listing toggle on the existing plans page.
- `rust/src/server/middleware.rs` — `is_public_site_path` lists the eight
  page paths, the two asset prefixes, and the five registration paths exactly.
  No `/site` path enters `is_unconditionally_public`.

Configuration: none. No configuration leaf was added, so M005's nine
restart-required `[public_site]` leaves stand unchanged and no reload-policy
row was added.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib public_stats -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
```

### Results

All local (macOS arm64); no CI job ran for this change set.

- `cargo fmt --all -- --check`: pass.
- Default Clippy with `-D warnings`: pass, no warnings.
- `--no-default-features` check and Clippy with `-D warnings`: pass, no
  warnings in either feature set.
- Full serial workspace suite: every test binary reports `test result: ok`,
  zero failures, run with `--test-threads=1`.
- `public_site`: 26 passed, 0 failed.
- `on_prem_admin_ui`: 21 passed, 0 failed.
- `public_site_content`: 15 passed, 0 failed.
- `public_stats` library tests: 5 passed, 0 failed, including the new
  `the_public_projection_omits_the_deprecated_bucket_but_keeps_its_traffic`.
- Tooling: the full `tests/tooling/` suite passes, including the new
  `tests/tooling/test_public_stats_disclosure.py`.
- Release-docs validator: `status: pass`.
- Ruff format, Ruff check, and Pyright: pass.
- Not run, and why: `cargo deny check` and `cargo build --locked --release`
  are gated on dependency or feature changes, and this milestone changed
  neither; the `--no-default-features` test suite is not run because
  repository policy never runs it (CI compiles and lints only).

### Runtime evidence

A throwaway `public-invited` instance ran on `127.0.0.1:11877` with an
isolated `HOME`, `XDG_DATA_HOME`, and `XDG_STATE_HOME`, an administrator
created through `eggpool users bootstrap`, and a local mock upstream on
`127.0.0.1:11999` serving the models `glm-5.3-flash`, `kimi-k3`,
`longcat-2.0`, and `deepseek-v4.1-flash`. Fourteen request rows exist: twelve
completed streaming requests across the first three models, one upstream error
row on the fourth, and one deliberately seeded `__deprecated__` row. A second
throwaway `local`-profile instance ran on `127.0.0.1:11878` for the
profile comparison.

Captured live facts:

- Switch off: "Statistics are not published."; no metric label; no model name.
- Switch on: the ten metrics and four per-model rows listed in section 2.
- Read budget: the 61st consecutive read from one peer answered 429. The
  loop recorded only that final status, so the 60 admitted reads before it
  are covered by the Rust test
  `the_public_stats_read_budget_refuses_a_peer_that_exhausts_its_window`,
  which asserts 60 reads at 200 and the 61st at 429.
- Cache: the live run did not demonstrate a TTL refresh. A model inserted
  after the first read was withdrawn by the catalog refresh into the
  `__deprecated__` bucket before the 60-second TTL elapsed, so the
  post-TTL read did not contain it. The cache's behaviour is covered by the
  Rust test `the_public_stats_read_is_served_from_the_cached_snapshot`, which
  asserts that two reads inside the TTL are byte-identical and that a row
  written after the first read is absent from the second, and by the unit
  test `cache_refresh_is_single_flight_and_ttl_expiry_refreshes_once`, which
  proves one refresh for sixteen concurrent readers and exactly one more
  after the TTL expires.
- Plan listing: unlisted 0 occurrences on the pricing page; listed 1 occurrence
  with name, description, price, and interval.
- Signup: public shell rendered; no csrf 422; wrong csrf 403; valid signup 303
  with one member created.
- Audit: one `user_admin_audit` row per console write.
- Browser: the home, stats, pricing, about, FAQ, quickstart, and signup pages
  were opened and read in the in-app browser; the numbers above are the
  browser's own readings of the rendered tables.

## 5. Defect found and fixed during this closure

**The public stats page published the catalog's shared `__deprecated__`
bucket as a model** (severity: medium, found by runtime observation, fixed
inside this uncommitted change set).

The catalog rewrites a withdrawn model's historical request rows into one
shared `__deprecated__` bucket. The per-model projection grouped by
`model_id` alone, so that bucket appeared in the published table as a model
named `__deprecated__` — an operator-internal artifact presented to anonymous
readers as if it were a model they could ask for. The dashboard's model page
already filters the bucket out; the public projection did not.

The fix keeps the approved shape. The per-model query excludes the bucket, and
the distinct-model count excludes it, while the request, token, and latency
aggregates still cover every row so the published traffic stays honest:

```sql
-- per-model rows
AND r.model_id != '__deprecated__'

-- distinct-model count, totals unchanged
COUNT(DISTINCT CASE WHEN model_id != '__deprecated__' THEN model_id END)
```

`original_model_id` was deliberately not used: it is outside ADR-0017
clause 5's approved disclosure, and using it would also have changed the
grouping the disclosure guard pins.

Two regressions keep the fix from regressing:
`public_stats::tests::the_public_projection_omits_the_deprecated_bucket_but_keeps_its_traffic`
runs the projection against a real migrated database and asserts the bucket
is absent from the per-model rows and from the distinct-model count while the
totals still count both rows; and
`tests/tooling/test_public_stats_disclosure.py::test_public_stats_projection_omits_the_deprecated_bucket`
reads both SQL constants and fails if either filter is removed.

The live page after the fix lists the four real models —
`glm-5.3-flash`, `kimi-k3`, `longcat-2.0`, and `deepseek-v4.1-flash` — and
the `__deprecated__` bucket appears in neither the per-model table nor the
distinct-model count, which reads 4. Its traffic is still counted in the
published totals, so `Requests` reads 14 for the fourteen rows in the table.
Before the fix the same page listed the bucket itself as a model row, with
`Distinct models` reading 1 while every seeded model's history sat in it.

## 6. Invariant review

- `local` is unchanged: the public router is mounted only under an
  operator-public profile, and a `local` instance answered 404 for every
  public path and read no public site row.
- The public site stays out of `is_unconditionally_public` and stays behind
  the operator-public profile check, before the access-state read. The tooling
  guard `tests/tooling/test_registration_surface.py` asserts that no
  `/site` path appears there.
- The nine `[public_site]` configuration leaves stay restart-required and no
  configuration leaf was added. `tests/tooling/test_public_site_surface.py`
  pins that set.
- Registration keeps its sessionless double-submit token, its deny-at-capacity
  per-peer throttle, its indistinguishable resend and recovery responses, its
  digest-only single-use tokens, and its reserved audit actor. The restyle
  changed the page's shell only.
- No credential, prompt, raw body, cache key, payment instrument, or provider
  payload enters a row, a log, a diagnostic, or a public page. The live page
  carried none of the seeded sentinels.
- A charge still derives only from a settlement record; a plan price stays
  display metadata, and the pricing page says so in its own note.
- Migrations stay append-only; v1 to v78 are not edited, and the new v79
  carries a checksum entry with both locks re-locked together.

One relaxation is recorded rather than hidden: ADR-0017 clause 10 deliberately
relaxes M005's "a public page performs no SQLite read" property to one bounded
singleton-plus-pages read per request, and the page falls back to the
generation baseline when that read fails.

## 7. Failure and recovery review

- A content read that fails leaves the page rendering the generation baseline
  rather than failing the request, and never renders a partial override.
- A stats read that fails renders the page without figures and says so; a
  cache entry that cannot be refreshed serves nothing rather than a stale
  figure presented as current.
- The cache refresh is single-flight, so a burst cannot multiply the
  aggregate. The unit test
  `cache_refresh_is_single_flight_and_ttl_expiry_refreshes_once` proves one
  refresh for sixteen concurrent readers and exactly one more after the TTL
  expires, without a sleep.
- The read budget denies at capacity rather than evicting, so a flood cannot
  displace a live bucket. The unit test
  `read_budget_denies_new_peers_at_capacity_without_evicting_live_buckets`
  covers the live-bucket refusal and the at-capacity refusal.
- Concurrent console writes to the same page are last-writer-wins on the
  stored row, and each write carries its own audit row.
- A restart loses only the in-process stats cache; the content store and the
  listing flag are durable. The live instance was restarted repeatedly during
  this closure and every stored edit survived.
- Malformed or unauthorized input is refused at the boundary: an unknown page
  slug is a 400, an oversized or malformed branding field is refused by the
  store's own validation, and a write without a session token or with a
  non-administrator principal is refused and writes no row.

## 8. Migration and compatibility review

One additive migration; no table rebuild, no data rewrite, and no
configuration change. `commercial_plans.listed_publicly` defaults to 0, so an
existing plan is not published by the upgrade. An existing operator-public
instance keeps its current branding and copy until an override is written.
A `local` instance mounts nothing new. The migration count moved 78 to 79
with the checksum lock and the runtime manifest re-locked together, and the
three pinned counts agree.

## 9. Security review

- The public pages are unauthenticated by design and are mounted only under an
  operator-public profile; the middleware's early return stays path-scoped.
- The statistics projection selects no provider, account, cost, byte,
  error-text, or identity column, accepts no caller-supplied period, and is
  bounded to 25 per-model rows. The guard reads the SQL itself rather than
  trusting the renderer.
- The read budget bounds anonymous read amplification per peer and refuses at
  capacity rather than evicting a live bucket.
- Every console write is CSRF-checked (session double-submit), fenced on the
  administrator role, audited, and redirecting. A refused write changes
  nothing.
- Operator-supplied markup is escaped in every page. The live about page
  rendered `&lt;b&gt;No tracking&lt;/b&gt;` rather than the markup.
- Operator assets keep the M005 rules: bare file names, an allowlisted media
  type, a 512 KiB cap, and `nosniff` plus `default-src 'none'`.
- The public pages carry no credential and no secret. The statistics page
  exposes no cost, no revenue, and no request identity.
- Diagnostics stay secret-free.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | The admin console was not signed in through the in-app browser, because that provider's form POST sent neither `Origin` nor `Referer` and the server's same-origin check refuses a request with no provenance header. The identical sign-in succeeded over HTTP with `Origin`, with `Referer`, or with both, and the refusal is the pre-existing M005-era behaviour, not an M015 change. | The console editor's visual presentation is unverified in a browser; its behaviour is verified over HTTP. | None required for correctness. A visual pass in a normal browser is optional follow-up. |
| low | The public pages were verified against a local mock upstream, not a real provider. | Token totals for the live run reflect the mock's usage reporting rather than a real provider's. The disclosure boundary, which is what this milestone owns, is proven against deliberately seeded sentinels and is independent of the upstream. | None. |
| low | Verification is local (macOS arm64) only; no CI job ran for this change set. | — | Run the matrix in CI before release. |
| low | `--no-default-features` is compiled and linted, not tested, matching repository policy. | — | None. |

## 11. Roadmap disposition

Milestone closed. The public-deployment roadmap moves from `active` to
`closing`; M015's dependency is satisfied and its own dependencies (M003,
M005, M006) are all closed. No other milestone in this subsystem was changed
by this closure.

## 12. Registry updates

Applied in the same change set:

- `plans/registry.md` — M015 moves `ready` → `implemented` with its closure
  record; the dated M012/M014/M015 implementation audit paragraph is extended
  with the M015 result and the blocked-work audit.
- `plans/subsystems/public-deployment-roadmap.md` — the Milestone 15 status
  row moves `ready` → `implemented`, and the status table records the
  closure record.
