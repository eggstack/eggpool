# AGENTS.md

## Skills

Load the matching skill before task work (in `.opencode/skills/`):

- `architecture` — runtime ownership, boundaries, request/wire invariants
- `development` — full lint/test matrix, focused targets per subsystem
- `deployment` — release artifact, systemd, installer ownership
- `documentation` — doc map, accuracy rules, what not to duplicate here
- `plan` — `plans/` lifecycle, numbering, closure passes

For runtime behavior changes, start at `architecture/README.md` + the
`architecture/overview.md` review index + the relevant deep dive. Do not copy
deep-dive detail into `AGENTS.md`.

Change-area index (all under `architecture/`; full module map is the
`overview.md` review index): routing/selection → `deep-dive-routing.md`;
providers/transport → `deep-dive-providers.md`; reload/restart →
`deep-dive-control.md` + `deep-dive-runtime.md`; deploy/backup/update →
`deep-dive-deployment.md` + `deep-dive-lifecycle.md`; wire/transcoding →
`deep-dive-transcoder.md`; integrations/connect → `deep-dive-integrations.md`.

## Layout

- Runtime (authority): `rust/src/` — `main.rs`/`cli.rs`/`lib.rs` entry,
  `runtime.rs` CLI adapter, `config.rs` + `secret.rs` +
  `config_reload_policy.rs` typed config and reload classification, `deployment.rs`
  deployment-profile vocabulary and fail-closed prerequisites, `error.rs` exit codes, `version.rs`
  package version, `server/` thin HTTP adapters, `coordinator/` +
  `coordinator/streaming/` (`coordinator.rs`, `execution.rs`, `terminal.rs`,
  `timeout.rs`, `types.rs`, `diagnostics.rs` behind `mod.rs`) request lifecycle,
  `coordination/` shared multi-instance coordination ports and their
  PostgreSQL implementation, `request/` admission,
  `wire/` protocol codecs, `routing/` + `accounts/` +
  `catalog/` + `quota/` + `health/` selection, `model_router.rs` affinity,
  `identity.rs` + `web_session.rs` + `user_budget.rs` + `instance_budget.rs` +
  `model_policy.rs` + `routing_policy.rs` + `personal_upstream.rs` on-prem user access, `providers/` transport,
  `commercial_plan.rs` durable commercial plan bundles,
  `theme.rs` the shared console theme system and the derived public palette,
  `public_latency.rs` the fixed first-token latency histogram both the
  aggregate writer and the public reader share, `public_geo.rs` the bundled
  country-granularity address index the ingress capture reads, `public_site.rs`
  public-site branding snapshot, `public_site_content.rs`
  stored public-site content and the plan listing flag, `public_site_markdown.rs`
  the code-owned Markdown subset the operator's own pages are rendered from,
  `public_site_docs.rs`
  code-owned public documentation topics, `public_offering.rs`
  the operator's stored public model offering and its published projection,
  `public_model_facts.rs`
  the pure model fact sheet and its provenance classes, `public_stats.rs`
  disclosure-safe public statistics projections (a rollup-backed week and a
  request-backed day), cache, and read budget,
  `email.rs` outbound SMTP + `registration.rs` pending registrations,
  tokens, and throttles (the non-admin authority path), `billing/` tariff,
  settlement record, and delivery (the `public-paid` boundary),
  `runtime_lifecycle/` generations + `reload.rs` +
  `task_supervisor.rs` + `security_events.rs`, `operations/` local lifecycle, `db/` +
  `rust/assets/db/migrations/` v1–v91 immutable +
  `rust/assets/db/postgres/` frozen v87 baseline, the PostgreSQL-only v88
  coordination schema, the paired v89 security-event CHECK migration, the
  paired v90 payment-replay migration, and the paired v91 capacity-policy
  migration.
- Reusable policy crates: `rust/crates/eggpool-model-routing/` (neutral validation/compilation only; selector execution and affinity cache stay in `rust/src/`), `rust/crates/eggpool-client-config/` (portable Codex/OpenCode projection, profiles, `epc1` tokens, V1/V2 renderers, TOML/JSONC-preserving mutation; EggPool `Config`/catalog/DB/key/endpoint/CLI/file IO stays in `rust/src/operations/integrations.rs`), `rust/crates/eggpool-provider-profile/` (secret-free sans-I/O provider-profile contract plus the canonical bundled asset at `assets/_provider_profiles.toml`; `rust/src/provider_profile.rs` is the only EggPool reader), `rust/crates/eggpool-wire/` (neutral sans-I/O wire kernel; execution stays in `rust/src/`), `rust/crates/eggpool-connect/` (narrow `eggpool-connect` binary: plan/install/verify/backups/restore/remove with byte-exact backups, atomic writes, automatic rollback; no Axum/SQLite/Eggress, no proxy/agent/daemon).
- Tooling only (never a runtime fallback): repo-root `pyproject.toml`, `scripts/`, `tests/tooling/`. `scripts/qualification_sbc.py` is the sole physical-SBC runner (loopback-only, aggregate-only, non-CI). `scripts/qualification_public_candidate_comparison.py` is non-shipping comparison tooling that drives that runner twice, refuses any config fixture that does not declare `[deployment].capacity = "public"`, and reports paired observed facts without a verdict; it authorizes no production change, and M009 ran the comparison and closed with a negative outcome, so the shipped runtime flavour and transport ceilings are unchanged. Native tests live in `rust/tests/` (serial; there is no `coordinator_c012`; streaming files are `coordinator.rs`, `execution.rs`, `terminal.rs`, `timeout.rs`, `types.rs`, `diagnostics.rs`).
- Config resolution: `--config` > `$EGGPOOL_CONFIG` > `~/.config/eggpool/config.toml` > `./config.toml`. Provider/upstream keys come from environment/`.env`, never committed; the server key lives under `[server]` (`api_key` via `eggpool newkey`, or `api_key_env`). Examples: `rust/config.example.toml`, `rust/config.local.example.toml`, `rust/config.sbc.example.toml`.
- Plans: `plans/` is append-only (`plans/README.md`, `plans/registry.md` is the control surface; pre-251 flat `001-*`…`250-*` are immutable history). See the `plan` skill before adding one. Past plan numbers in this file go stale — link the registry, never paste plan history here.

## Commands (run from repo root)

```bash
# Fast loop
cargo fmt --manifest-path rust/Cargo.toml --all
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1

# Before push (mirrors CI `check` job) + no-default guard
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv sync --locked
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1

# Focused: single target / single test (see development skill for subsystem index)
cargo test --manifest-path rust/Cargo.toml --test <target> -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets <test_name> -- --test-threads=1

# Dependency/feature changes only
cargo deny --manifest-path rust/Cargo.toml check
cargo build --manifest-path rust/Cargo.toml --locked --release
cargo tree --manifest-path rust/Cargo.toml -e features
cargo tree --manifest-path rust/Cargo.toml --duplicates
```

Notes: Rust tests must run serial (`--test-threads=1`). Strict Clippy
(`-D warnings`) is an invariant — no baseline allowlist, narrow justified
allows only. CI runs no-default only for `check`/`clippy`, never `test` —
keep the full `--workspace --all-targets -- --test-threads=1` shape when
running no-default tests locally. `uv sync --dev` for local tooling work,
`uv sync --locked` for CI parity. Ruff covers `scripts/` +
`tests/tooling/`; pyright strict covers `scripts/` only. CI skips docs-only
changes (`docs/`, `architecture/`, `plans/`, `.opencode/skills/`, `CHANGELOG.md`, `AGENTS.md`).

Docs changes: `scripts/validate_release_docs.py` enforces README phrases,
target matrix, and local-link integrity for `README.md` + release docs —
run `uv run python scripts/validate_release_docs.py` for any of those files.
Verify CLI/endpoint examples against a real binary with an isolated home:
`HOME=$TMP EGGPOOL_CONFIG=$TMP/config.toml` + `newkey`, pre-create the data
dir, then `serve` (it daemonizes), curl, `stop`.

## Conventions agents miss

- The public model offering chooses what the public site lists and nothing else.
  `public_offering.rs` is the only store, the published set is the operator's
  declaration intersected with the routing owner's servable projection, and
  publication is never admission: an omitted model stays callable, and
  `/v1/models`, discovery, admission, authorization, routing, and health are
  unchanged. A fact carries its class, and unknown is never zero.
- The public model directory is derived from the offering projection, never
  from the catalogue or from traffic: a published model with no traffic still
  has a page, an unpublished identifier gets the uniform not-found response,
  and the comparison page's only caller-controlled input is the bounded pair
  drawn from the published vocabulary, with the canonical at the unfiltered
  path. A page's fact sheet and its benchmark panel read one set of rows, so
  a page never denies a score it shows, and a compared benchmark row names
  the model it belongs to.
- The public fact sheet keeps its nine keys and five classes. An operator
  display name reaches a model's public labels only while it is in the
  published offering, under one precedence — routing-policy metadata overlay,
  stored `model_info_overrides.display_name`, configured
  `[model_info.overrides].display_name`, then catalog — with blank values
  ignored, operator tiers `OperatorDeclaration`, and the catalog tier
  `UpstreamCatalog`. Every non-empty `Fact.source` renders visibly and escaped;
  effective limit provenance names the supplier chosen after catalog parsing,
  deterministic provider-minimum merge, and overrides (parsed catalog values
  are not unknown and merged values are not blanket `conservative`). The
  console facts form is reachable for a known catalog model with no canonical
  row, prefills only from the stored override, and states truthfully what is
  public, what blank means, what hiding covers (all benchmark sources, rows
  retained and republishable), and that publication grants no access; the
  admin/CSRF/unknown-model fences and audit remain.
- The model-info store's producer is the operator path plus bounded local
  provider-catalog materialization (startup after a successful catalog refresh
  and the generation-leased `catalog_refresh` follow-up, missing/due rows up to
  `max_models_per_cycle`, computed status/TTL with the provider-catalog floor);
  no external fetcher exists in this build: an enabled external model-info
  source publishes nothing, the configuration says so, and the catalogue
  refresh merges rather than replaces, so an operator's own facts survive it.
  The retired keys `model_info.refresh_interval_s`,
  `model_info.include_in_models_endpoint`, and
  `model_info.store_raw_observations` are tolerated and ignored until 0.9.1.
- Operator routing policy lives in SQLite (v69), not configuration: a stored
  row overrides, absence inherits the config baseline and then the upstream
  fact, and an unreadable snapshot fails closed. `models.expose_mode` stays
  parseable but inert; the stored mode drives discovery. Capacity caps are
  v90 rows (`key_kind` provider / provider_model / account) with
  `max_concurrent`, `queue_depth`, `wait_budget_ms`, and `enabled`; a
  disabled or zero cap contributes no permit, and every applicable key
  intersects. Do not add rank, window, or new capacity columns without
  their milestone.
- `routing-policy-capacity` M003 owns the closed `provider`, `provider_model`,
  and `account` cap vocabulary. Single-mode caps remain process-owned in
  `rust/src/routing/capacity.rs`; multi-mode enforcement also uses lease-backed
  PostgreSQL v88 coordination permits from that same vocabulary. The router
  acquires the canonical shared set after local admission and the probe check,
  before shared quota; the live node lease fences shared usage and failures
  fail closed. M003's process-owned queue/wait/overflow and metrics remain
  unchanged; no shared queue or new refusal is introduced. Do not add a cap
  kind, queue, refusal, schema, configuration leaf, or routing score. Do not
  add a semaphore to `providers/client_pool.rs` or reuse
  `routing.inflight_penalty` as a cap.

- The shared persistence contract lives in `rust/src/db/contract/` and the
  schema authority is `rust/assets/db/schema_manifest.json` validated by
  `db::schema_manifest`; domain modules call typed operations, and only
  `rust/src/db/` adapters may import a driver or embed SQL. `tests/tooling/test_persistence_boundary.py`
  enforces the shrinking unported-module allowance. Existing `Database`
  compatibility wrappers stay through the M003-M005 domain ports. Never change
  schema, migrations, or the trigger-effect manifest without the ADR-0042
  paired-migration rule. PostgreSQL is a default-on `postgres` feature behind
  the same contract; `rust/src/db/postgres.rs` owns the bounded pool/TLS/lease
  and `db/sql.rs` the narrow adapter (no SQL transpiler or automatic SQL
  translation). SQLite v1–v91 and `rust/assets/db/migrations/checksums.json`
  are immutable; the v87 PostgreSQL baseline and
  `rust/assets/db/postgres/checksums.json` are generated only by
  `scripts/generate_postgres_schema.py --write`. SQLite-only maintenance and
  backup commands must type-refuse under PostgreSQL, `[database].url_env` names
  the environment variable (never the URL), and `[database].backend` is
  restart-required with no SQLite fallback. `[cluster].mode = "multi"` is a
  separate restart-required selection, valid only with an operator-public
  profile, `[database].backend = "postgres"`, and the compiled `postgres`
  feature; never silently downgrade it to single mode or SQLite. Shared SQL
  must stay portable to both backends: boolean aggregates use
  `SUM(CASE WHEN ... THEN 1 ELSE 0 END)` and nullable filter parameters carry
  `CAST(?N AS TEXT)`; `tests/tooling/test_postgres_sql_portability.py` guards
  both classes and `postgres_read_compatibility` executes the affected reads
  on both backends. PostgreSQL shared-coordination transactions acquire each
  operation's sorted, deduplicated session advisory locks before `BEGIN` so
  the `SERIALIZABLE` snapshot is taken after the lock wait; keep the
  in-transaction advisory locks as reentrant defense, unlock in reverse order on
  every exit, and discard the pooled lease on any partial-acquire or unlock
  failure. PostgreSQL coordination hot paths keep the M025/M026 boundaries:
  lock keys normalize sorted/deduplicated with exclusive dominating shared;
  non-node keys stay exclusive, only hot operations share the node key, and
  `renew_node_lease` is the sole node-lease writer under the exclusive node
  lock (30 s TTL, 10 s renewal due cadence; missing/expired lease fails closed,
  with `consume_token_rate`'s documented point-in-time exception). Hot
  operations verify the live lease read-only, active reads filter expiry, and
  bounded `prune_expired` is the sole reclaimer; do not restore per-request
  lease writes or broad expiry DELETEs. Each physical connection owns its
  bounded prepared-statement cache (dropped with the connection), and
  `last_insert_rowid()` resolves `eggpool_lastval()` lazily and fallibly. Only
  PostgreSQL `DatabaseError::BackendBusy` on a direct publication/finalization
  path maps to `EndpointError::BackendBusy` (HTTP `503`, `Retry-After: 5`,
  stable `service_busy` code, secret-free body); generic database errors, SQLite
  busy, and `PublicationError::Compensation` stay non-overload. Transport
  ceilings (1,024 connections and 1,024 in-flight requests), the
  `current_thread` runtime, PostgreSQL pool range/timeout, finalization
  supervisor capacity 256, raw-body budgets, and fairness defaults remain
  operating boundaries; see `docs/deployment.md` ("Scaling and overload
  guidance") and `architecture/deep-dive-database.md`.
- `rust/src/config_reload_policy.rs::classify_transition` is the only
  reload-vs-restart authority. Mutation paths classify before atomic replace;
  server `rehash` reclassifies before publication. Mixed changes are wholly
  restart-required; diagnostics stay secret-free. `[integrations].advertise_base_url`
  is live-reloadable profile output only and never changes the listen socket;
  do not overload `[server].host` for client advertisement.
- Account identity carries no legal attestation. The retired
  `redistribution_approved` key is tolerated for one release as an ignored,
  unserialized `Option<bool>` on `AccountConfig`; operator-public profiles
  require at least one enabled upstream account, and upstream terms compliance
  is the operator's responsibility. Reload policy carries no row for the
  retired key.
- The public site is gated twice: the router mounts `/site` only under an
  operator-public deployment profile, and `server/middleware.rs::authenticate`
  returns early for a public path before the access-state read. Do not add
  `/site` to `is_unconditionally_public`, which is profile-blind. Operator
  assets are untrusted input: bare file names, an allowlisted media type, a
  512 KiB cap, and `nosniff` plus `default-src 'none'` on the response.
- The public documentation section is code-owned, not stored:
  `rust/src/public_site_docs.rs` holds the fixed six-topic vocabulary, and the
  seven `/site/docs` paths are exact literals in
  `server/middleware.rs::is_public_site_path`. Extend the vocabulary in the
  module, never in the database, and never as a stored page; the stored page
  vocabulary stays at eight slugs. Discovery is code-owned too: `/site/robots.txt`
  and `/site/sitemap.xml` are exact literals in the same predicate, never in
  `is_unconditionally_public`, the robots document names neither the console nor
  the API, and the sitemap is generated from `PAGE_SLUGS` plus `topic_path` rather
  than from a second list. One origin supplies every absolute public URL —
  canonical, social, sitemap, and the documentation `{origin}` token — and it is
  `[registration].base_url` projected onto `ServerState`, never a reflected `Host`
  header; a leaf carrying whitespace or a control character counts as undeclared.
  The favicon fallback is same-origin (`/site/static/favicon/brand`) because
  `img-src 'self'` would block a `data:` icon.
- The public appearance is operator-stored on the existing `public_site_state`
  singleton (nullable overrides added by migration v80), not configuration. The
  stored theme has three states: empty renders the code-owned
  `rust/src/theme.rs::PUBLIC_DEFAULT_PALETTE`, `console` renders
  `[dashboard].theme`, and a bundled name renders that theme. A name that is
  none of the three normalises to the public default, never to the console's
  theme. Every stored colour is a seed for the same readability derivation as
  the theme's own colours, and a theme-projected *neutral* is capped at 12%
  saturation first; a stored colour is never capped. Do not add a public
  appearance config leaf or a second state table, or bypass the derivation.
- The public pricing page publishes an offer and rates, never a policy:
  `rust/src/public_site_content.rs::listed_plans` selects no `policy_profile_id`
  and no `enforcement`, and `server/public_site.rs` words a spend cap as a usage
  cap. `public_rates` aggregates the highest `billing_tariff_revisions`
  revision per `model_id` alone and never selects `provider_id`; when providers
  disagree on a component the published value is the highest and the row is
  marked an upper bound. Console plan authoring calls
  `CommercialPlanService` under `with_browser_admin_session` and reuses
  `parse_limit_spec`; do not write the plan tables from a handler, add a price
  configuration leaf, or cache either projection.
- The public statistics page accepts one of eight trailing periods, and nothing
  else: `1h`, `6h`, `12h`, `24h`, `2d`, `7d`, `14d`, or `30d`; the period is its
  only caller-controlled input. A span of at most twenty-four hours reads
  `requests`, while a longer span reads `usage_rollups`. The week remains
  aggregated from `usage_rollups` (every key dimension except the model summed
  away), and the day remains scanned from `requests`, the only source of exact
  p50/p99 time-to-first-token percentiles; a sum cannot produce them. Provider
  share follows aggregate-backed periods only, geography request-backed periods
  only, and the thirty-day period publishes estimated time-to-first-token
  percentiles. Do not turn the week into a seven-day request scan or move the
  day's SQL onto the aggregate store. No query parameter changes a granularity,
  a series bound, a threshold, or a figure beyond the period. Newly stored
  `input_tokens` excludes cache reads, so cache-read share is cache reads over
  canonical prompt tokens (uncached input plus cache reads). The ratio is
  derived once in `eggpool-wire`'s `CanonicalUsage` and projected by
  `public_stats.rs::cache_read_share_pct`. Historical rows retain their earlier
  input convention and can understate a mixed-window share. Never call this a
  hit rate.
- The public statistics page is interactive and runs no program (ADR-0028). The
  metric control is a native radio group over the four already-published
  metrics - requests, errors, input tokens, output tokens - and the stylesheet
  shows exactly the checked panel. It carries no query parameter, no
  fragment, no server-side view state, and no stored setting, so it is not
  caller-controlled state and it does not reopen ADR-0024's window. Every
  published figure is also text in a chart-aligned table; the tooltip is a
  pointer and focus convenience, never the only copy; the cross-highlight
  changes emphasis and never content. Keep the surface script-free: no
  client program, no third-party asset, no web font, and no new colour
  outside the projected palette roles.
- `rust/src/public_site.rs::SITE_CSS` owns the public pixel design system. Its
  geometry uses projected palette roles and works across all fifty bundled
  themes; sprites are server-rendered SVG rectangles, not image assets. Keep the
  surface script-free and free of third-party assets, and keep every animation
  rule inside `@media (prefers-reduced-motion: no-preference)`.
- The public data pages lead with a page head. The model page, the directory,
  the comparison, and the statistics page render `site-page-head` with a
  display title, and the model page adds a `site-crumbs` breadcrumb that keeps
  the published identifier on the page. A fact sheet's label column is a label
  and its value column is a metric, so both take the metric tile's roles, and
  the class and the definition stay quiet because the methodology block states
  them again. Only the text `public_model_facts::UNKNOWN` is set apart;
  `NOT_PRICED` is a fact the instance holds, not an unknown one. The metric
  strip is one strip divided by hairlines, not isolated cards, and the fact,
  benchmark, and directory tables carry a width floor so a phone scrolls them
  instead of crushing a column. A note is prose and reads at the reading
  measure, and a table's column label reads as one word: the table scrolls
  rather than splitting a label. Keep the published headings' text intact:
  the closed milestones' tests pin it.
- The public charts are drawn in the reference guide's two forms, and the pages
  that carry them are flat. The statistics page's traffic chart is dense
  columns with the period's labels across the top and a chip legend; the
  model page's own daily traffic is a smooth area over a raw bar strip on a
  dashed baseline with the days along the bottom, beside an aligned table of
  the same figures. `rust/src/public_site.rs::SITE_CSS` owns the marks and
  `server/public_site.rs` owns the renderers; the model's daily series is the
  monthly projection the page already reads, so a model with no published row
  states the empty state rather than drawing an empty chart. The statistics,
  model, directory, and comparison pages render their sections through
  `flat_sections`, so a section is separated by a hairline instead of nested
  in a card, and a section head is a title and one sentence over a dotted
  rule. Keep every published figure available as text, keep the marks inside
  the projected palette roles, and keep the surface free of any program.
- Public HTML carries its own stricter content security policy
  (`default-src 'none'`, `style-src 'unsafe-inline'`, `img-src 'self'`), and
  the console keeps its own. The statistics chart remains server-rendered
  inline SVG.
- The front door is a third, separate gate. Under an operator-public profile
  the apex answers with the public site for a visitor who is not a signed-in
  operator and with the console for one who is, so `build_router` mounts `/`
  on exactly one branch and `server/middleware.rs::is_public_front_door` never
  enters `is_unconditionally_public`. A closed instance keeps the console at
  the apex.
- The signed-in member's own surface is part of the public product, not a
  doorway into the operator console. Under an operator-public profile the
  sign-in page and every member page render in the public design language:
  the operator's brand, the projected public palette, the public navigation,
  a member navigation, and a route back to the public site. The member
  surface is server-rendered and script-free, so it is served under the
  public content security policy; the console keeps its own. One gate owns
  the decision — `server/member_surface.rs::public_member_page` takes the
  deployment profile and the principal's role — so a closed instance and an
  administrator keep the console unchanged, and a second gate must never
  appear. The member surface lives in `rust/src/server/member_surface.rs`;
  `server/public_site.rs` exposes only the internals its shell needs. Do
  not add a client program, a palette colour, or a console stylesheet to it.
- The member's client configuration is rendered from a narrow snippet context,
  never from the operator's. `operations/integrations.rs` owns the target
  vocabulary and the eleven renderers; the member path reads
  `ServerState::public_origin()` — `[registration].base_url` — and never
  `resolve_advertised_base_url` or `detect_lan_ip`, and the rendered text
  carries the name `EGGPOOL_API_KEY` where the operator's path embeds a
  resolved key. The operator's command-line output stays byte-identical apart
  from a renderer's own timestamped warning line; the member's path is a
  separate entry point, not a widened operator context.
  Every context that carries a base-URL root derives it through one rule —
  the base URL without its `/v1` suffix — so a root means the same thing on
  every path that carries one, and the member's context derives it from its
  own normalised base URL. The member's model chooser carries its query value
  percent-encoded, so an identifier that holds a reserved character still
  resolves to the model it names.
- The member's support page reads an allowlist, never the whole snapshot. The
  operator's one stored contact destination lives on the `public_site_state`
  singleton (migration v86) and is edited at `/admin/site`; the page states
  the contact, the intake paths the instance serves, and the instance's own
  condition, and publishes no provider, no upstream account, and no model
  count. The route is mounted only under an operator-public profile.
- Every post-admission inference response carries `x-eggpool-request-id`, and
  the member's own request log reads the same identifier. The response also
  carries `x-proxy-request-id`, the compatibility alias the gateway has
  always written; both names carry the same bounded value and are written
  from one place, so a later change must not treat the second name as a
  defect. The identifier is response-only, bounded to 128 characters, and a
  client-supplied copy of either name is never forwarded upstream. The log's
  read is member-scoped, keeps the `request_kind = 'logical'` predicate, and
  selects its columns explicitly: no provider, no upstream account, no client
  address, and no raw error text.
- Self-service registration is an unauthenticated write surface, fenced four
  ways: the router mounts the five `/site/*` routes only when
  the profile is operator-public *and* `[registration].enabled`; each handler
  demands the sessionless `eggpool_public_csrf` double-submit cookie; each
  action passes `RegistrationThrottle` and answers `429` at capacity; and only
  a `selector`+`digest` pair is stored, never a raw token. A `pending_registrations`
  row is written even when verification is off, because it is the only durable
  address-to-member link recovery can follow — retention therefore deletes only
  rows whose `consumed_at` is still NULL, and a consumed row outlives its
  `expires_at` on purpose. The reserved audit actor
  `REGISTRATION_ACTOR` (`registration`) is not a user id — never create a user
  with that name. Do not add these paths to `is_unconditionally_public`.
- Invitation acceptance is the other unauthenticated write path: mount `/site/invite`
  only under an operator-public profile with `[registration].invitations_enabled`;
  its POST requires the sessionless `eggpool_public_csrf` double-submit cookie and
  the separate `ThrottleAction::Invite` budget, and invitation credentials stay
  selector+digest only. The inviter still depends on a usable SMTP mailer, and
  `[registration].base_url` remains the single origin prerequisite for
  `public-paid`. Do not change `identity.rs::create_member_with_fence` or add this
  path to `is_unconditionally_public`.
- `rust/src/error.rs` owns process exit codes only (`AppError`/`BootstrapError`).
  HTTP/status mappings live with their owners: `coordinator/endpoints.rs`
  (`EndpointError::status`), `coordinator/finite.rs` (provider-failure
  statuses), `server/middleware.rs` (generation errors) — read the owning
  module before adding variants, keep context explicit, retain causes.
- `runtime.rs` adapts CLI to operations; reusable lifecycle lives in
  `operations/lifecycle.rs`, compact proxy/provider health aggregation in
  `operations/status.rs` (shared readiness with `readyz`, no outbound probes,
  secret-free). Keep `server/*` thin (no coordinator retries/finalization).
- No Python runtime fallbacks; no new restart/reload key lists; no buffering
  arbitrary native streams. Credentials, prompts, raw bodies, cache keys stay
  out of persistence/logs/diagnostics.
- Routing is deterministic and load-based, never cost-based. Selector
  (virtual-model) decisions run before provider/account routing and cannot pin
  an account, bypass health/quota, or reselect after submission.
- Wire changes preserve canonical intent and never chain translated payloads.
  Build complete immutable generation candidates before publication; fail
  closed on commit or ownership ambiguity.
- Inference admission is owned by `coordinator/endpoints.rs`: one endpoint
  execution call, one parsed body reused for finite/streaming selection, depth
  validation, model mutation, and `from_admitted` construction. Native
  no-rewrite dispatch retains the ingress `Bytes` backing allocation.
- Attempt preparation may borrow generation/request data only synchronously;
  `PreparedUpstreamAttempt` is fully owned before `submit_once` is awaited.
  `ProviderClientPool` publishes an immutable nested provider/account topology
  and closes it atomically; do not reintroduce per-request topology mutexes or
  allocated tuple lookup keys.
- Performance boundaries are evidence-gated: keep the single SQLite gate,
  streaming mpsc bridge, Tokio `current_thread` runtime, and routing selection
  lock unless comparable loopback measurements justify a narrowly scoped
  change. Public `FiniteRequest` / `CompactAdmittedRequest` shapes are
  compatibility surfaces. Native Responses observation shares the canonical SSE
  decoder and folds bounded terminal/usage facts without buffering streams.
- `--no-default-features` must still compile/test; it keeps direct/non-SSH
  proxy paths and rejects SSH proxy config as `TransportError::ProxyConfiguration`
  before dialing. Default SSH is the root `ssh` capability forwarded to
  Eggress 1.0.12 (`eggress-outbound/ssh` plus the compat crate's SSH
  translation support); there is no Eggpool SSH executor fallback.
- Cancellation-path tests must synchronize on an observable fixture boundary or
  invariant under a bounded timeout. Do not use fixed millisecond sleeps or
  yield-count loops to guess worker/proxy/pool-waiter state.
- `rust/src/wire/adapters.rs` is EggPool-owned seam code, explicitly not part of
  the extractable `eggpool-wire` kernel; kernel modules must never import
  runtime state. `wire_extraction_contract` + `wire_kernel_boundary` guard the
  seam — run both for any `rust/src/wire/` change.
- Provider-profile facts live in exactly one editable asset,
  `rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml`, owned
  by the shared contract. Never re-add a bundled profile file, and never let
  `api_key`, `api_key_env`, `value_env`, or any other secret reference into
  profile data — the parser rejects them. Discovery evidence never proves a
  credential, and bundled model-wire hints stay `fixed = false` unless
  first-party evidence plus a runtime guarantee both exist.
- `deny.toml` + `cargo deny` is the license/advisory/source policy; `Cargo.toml`/`Cargo.lock`
  changes also need the locked release build + serial suite above.
- Provider transport is exact-pinned to `eggfetch-core =0.4.1` with
  `native-http1,tls-rustls` (not the `http1` alias or `standard-http1`),
  excluding high-level URL/retry/redirect/Basic-auth, built-in proxy, and
  HTTP/2/3. EggPool maps Eggfetch's typed `TransportFailureKind` after its
  pool, timeout, request, proxy, and custom-dialer categories; provider-side
  Hyper/Rustls error-chain inspection is removed. Provider proxy dialing is
  exact-pinned Eggress `1.0.12` `eggress-outbound` via `connect_tcp_detailed`
  with a typed kind/stage adapter (no message-string classifier).
  `operations/update.rs` remains a separate Hyper/Rustls owner. Downstream
  HTTP/1 is exact-pinned `eggserve-server =0.4.0` with `tower` (server-owned
  `TowerToEggserve` into the existing Axum router).
- Branch `main`, imperative commits. Never commit secrets, API keys, or `.env`.
