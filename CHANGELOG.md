# Changelog

All notable changes to EggPool are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

_No unreleased changes yet._

## [0.9.0] - Unreleased (release candidate)

Release candidate prepared for publication; no immutable tag or artifact has been published yet.

### Added

- **Multi-mode concurrency caps now use shared lease-backed permits.** In
  multi mode, the router acquires an atomic PostgreSQL permit set for the
  existing provider, provider-model, and account cap keys after local
  admission and the probe check, before shared hard-quota reservation and
  upstream submission. The permits are fenced by the live node lease, renewed
  using database time, and fail closed if coordination is unavailable. Single
  mode retains process-owned caps and M003's local queue/overflow behavior;
  no shared queue, new cap kind, refusal, schema, or configuration leaf was
  added.

- **A declared public capacity posture states its own admission-rate
  scenario.** An instance that declared `[deployment].capacity = "public"`
  now prints one informational line in `eggpool check-config` and in the
  serving process's startup output: the effective global admission rate, a
  labelled one-second illustrative scenario duration, and the concurrency
  that rate implies over that duration. The duration is a code-owned
  assumption, not an observed mean, so the line is a scenario calculation and
  not observed concurrency, available capacity, a throughput prediction, a
  service-level agreement, or a guarantee. `local` and `inherit` print no
  such line, the line never changes an exit status or a refusal, and the
  deployment guide now separates the downstream connection and in-flight
  ceilings, each provider client's pool limit, and the retained
  ingress-byte reservation instead of publishing a combined open-stream
  bound. The enabled-account prerequisite is described as the validation
  arithmetic it is, not as a count of physical connections.
- **A declared public capacity posture bounds retained request bytes per
  user.** The process-wide raw-body budget was a single counter, so one
  caller could hold every retained request byte the instance allowed. Under
  an explicitly declared public posture the budget is now bounded twice: a
  512 MiB process-wide ceiling and a 64 MiB share per authenticated user,
  with an internal selector serialization charged to the user whose request
  caused it. Both values are code-owned; no configuration leaf was added. The
  aggregate ceiling stays authoritative, so an exhausted instance still
  refuses every caller until reservations are released, and the per-user
  share never reserves capacity for another caller. A byte-budget refusal is
  the instance's existing backpressure refusal - the same `429`, the same
  `Retry-After` - and the `X-EggPool-Admission-Scope` header now separates
  the exhausted global byte ceiling, the exhausted per-user share, and the
  tracked-principal limit from each other and from short-window rate
  limiting, without publishing a count or an identity. The configured
  per-request maximum stays a maximum, not an admission promise, and
  `local` and `inherit` keep the aggregate formula and the no-share
  behaviour they had.
- **A declared public capacity posture supplies the admission rate the operator
  left unset.** The short-window admission limiter had two operator-facing
  rate leaves and no default, so an instance that declared the public
  capacity posture and configured one of them ran with the other rule
  disabled and a single caller could take the whole instance. A declared
  public posture now supplies 120 requests per minute for one principal and
  180,000 a minute across the instance for the half the operator did not
  configure. A configured rate always wins and is never replaced, rounded, or
  lowered; a member's own rate tier narrows the per-principal rate and is
  never raised by the default; `local` and inherited postures are unchanged.
  The refusal is the instance's existing admission refusal - the same `429`,
  the same `X-EggPool-Admission-Scope` header, and the same `Retry-After` -
  and the console and a startup notice state both effective values, so the
  ceiling is never a number only the code knows. The instance-wide rate's own
  configurable ceiling moves from 60,000 to 600,000 requests per minute, so
  the code-owned default is expressible by an operator.
- **An instance states its intended capacity, and a declared public posture
  that is not backed by the facts it needs refuses to start.** The deployment
  profile says who an instance serves; it did not say what the instance is
  sized for, so a public deployment inherited the generous local defaults. A
  new three-valued `[deployment].capacity` leaf carries that intent:
  `inherit` (the default) takes the posture from the deployment profile and
  changes nothing, `local` states that the instance fronts a local or
  on-prem model, and `public` states that it fronts datacenter providers.
  Only an explicitly declared `public` posture is checked, and it is checked
  against the facts it depends on — an upstream fan-in of at least 64
  connections on one enabled provider, an admission wait of at most 10
  seconds on every enabled provider, and at least one declared admission
  rate — so a missing one is refused naming the configuration key instead of
  starting a half-configured instance. `eggpool check-config` states the
  resolved posture and whether it was declared. The posture is an intent, not
  a measured envelope: no default, timeout, pool size, admission outcome, or
  response status moved.
- **A member's client configuration derives its base-URL root by one rule, and
  the model chooser encodes the model it names.** The member's context used to
  trim trailing slashes off the raw declared origin while the operator's four
  sites derived the root as the base URL without its `/v1` suffix, so an
  instance whose public origin carries a path prefix gave the two paths
  different roots. Every context that carries a root now derives it through
  one shared rule, and the member's context applies that rule to its own
  normalised base URL. The per-target model chooser now carries the chosen
  model as a percent-encoded query value instead of an HTML-escaped one, so
  an identifier that holds a reserved character still resolves to the model
  it names. The operator's own rendered command-line configurations are
  unchanged, byte for byte, apart from the `opencode` renderer's own
  timestamped warning line.
- **A response carries one request identifier under two names, and the plan
  that said otherwise now says what the code does.** The gateway already
  wrote `X-Proxy-Request-Id` on the responses the coordinator built, and the
  server layer added `X-EggPool-Request-Id` beside it, so a client received
  two names for one identifier with only one of them documented. One place
  now owns the response identifier and writes both names from one bounded
  value, so the two cannot drift apart, and a refusal after admission carries
  the same pair a success carries. The published documentation names both
  headers, states that they carry the same value, and says which one the
  member's own request log shows. Milestone 057's plan no longer claims that
  no response-side request identifier header exists in the server layer.

- **A member of a public instance gets a client configuration they can copy.**
  The eleven supported coding harnesses are rendered for the member, from the
  origin the instance declares for its public surface and from the models that
  member is actually allowed to call. The rendered text names the environment
  variable the member's key belongs in — never a resolved secret, because the
  server does not have it — and it names the instance's declared origin, never
  a LAN address or a listen socket, so a configuration copied on a laptop
  still works from outside the operator's network. The operator's own
  command-line path is unchanged: it keeps its resolved key, its LAN-derived
  base URL, and its lifecycle actions, and the two paths share one renderer
  through a narrow context that carries only what a member's context means.
  An instance that declared no public origin renders no configuration at all
  and says so.
- **A member of a public instance can find the operator and see whether the
  instance is serving.** The operator declares one contact destination — an
  email address or an absolute URL — in the console, and the member's support
  page states it, states the intake paths this instance actually serves, and
  states the instance's own condition: whether it is ready, whether it is
  serving, and when that was observed. The page publishes nothing about any
  upstream: no provider, no account, and no model count reach it, because the
  page reads an allowlist rather than the operator's own status struct. The
  stored contact is one bounded column on the existing public-site state, and
  an empty submission clears it.
- **A member of a public instance can see their own requests.** Every
  post-admission inference response now carries `x-eggpool-request-id`, the
  instance's own identifier for the logical request, and the member's request
  log shows the same identifier next to the model, the credential, the
  outcome, the token counts, the cost, and the latencies of their own
  requests, newest first. The log reads only the member's own logical
  requests: no other member's row, no internal selector child, no provider,
  no upstream account, no client address, and no raw error text. A
  client-supplied copy of the header is ignored rather than forwarded.

- **A member of a public instance is served the public product, not the operator's console.**
  Under an operator-public deployment profile the sign-in page and every page a member owns — the
  overview, the account, the models, the usage, the password, the one-time credential page, and the
  administrative refusal — render in the public design language: the operator's brand, the projected
  public palette, the public navigation, a member navigation that scrolls rather than wraps, a route
  back to the public site, and a sign-out action that posts the session's request token. The surface
  is server-rendered and carries no client program, so it is served under the public content security
  policy. The sign-in page is the product's front door rather than a bare form: it names the brand
  and offers the intake paths the instance actually serves. The member's overview states the
  member's own models, credentials, usage, and remaining allowance, and a newly issued credential is
  still shown once and never again. One gate decides all of this, and it takes the deployment profile
  and the principal's role, so a closed instance and an administrator keep the console unchanged. The
  console's own defects were repaired with it: an in-content link now takes the theme's link colour
  instead of the browser's blue, and the console's member pages regain the navigation burger that
  reveals their navigation on a phone. No route, query, figure, stored value, migration, or
  configuration leaf changed, and no member feature changed its behaviour.
- **An operator can declare which models this instance offers to everyone.** The public
  model offering is stored, ordered operator state, bounded at one hundred models, edited in the
  console at `/admin/site/offering` and read with `eggpool models offering`. The published set is
  the declaration intersected with the models the instance can actually serve, and it is never
  derived from the catalogue, from discovery, or from traffic. Publication is not access: a
  published model is described on the public site, a model the operator does not publish stays
  callable, and admission, authorization, routing, discovery, and `/v1/models` are unchanged. An
  empty declaration publishes nothing, and a declared model the instance cannot currently serve is
  named as withheld rather than dropped.
- **Every published model carries a fact sheet that says what each fact is.** Each fact states
  its class — a measurement this instance took, an operator declaration, an upstream catalogue
  fact, an operator's author map, or a third-party claim — and a fact that is unknown stays
  unknown: it is never published as zero, and a missing fact is absent rather than empty. The
  limits follow one fixed precedence, the price join distinguishes *Not priced* from *Free*, and
  the benchmark join is bounded to the page's own identifiers.
- **The public site gains a model directory and a page for every published model.** `/site/models`
  lists what the operator publishes in the operator's order, and each published model has a page
  of its own. A published model that carried no traffic still has a page, and the page says that
  the window carried no traffic rather than publishing zeroes. The directory and its pages are
  derived from the offering projection, never from the trailing-week leaderboard, and an
  unpublished identifier receives the uniform not-found response and is never reflected.
- **A visitor chooses the pair on the comparison page.** `/site/models/compare` carries two
  bounded selects over the published vocabulary, and the default pair is the first two published
  models in the operator's order. A pair naming a model the instance does not publish falls back
  to the default and is never reflected, the pair is the page's only caller-controlled input, and
  the canonical stays the unfiltered path.
- **An operator can supply the facts about a model, and the configuration stops promising a
  fetcher.** Benchmark rows, per-model facts, and the hidden benchmark sources are written
  through one audited service, from the console and from the command line, and a benchmark row is
  validated by the public reader's own rules so a written row is a published row. The catalogue
  refresh merges rather than replaces, so an operator's facts and their provenance survive it.
  This build has no external model-info engine: an enabled external source publishes nothing, and
  the configuration example and the startup check now say so instead of describing a fetcher that
  does not exist.
- **The public statistics page publishes a third window.** The trailing thirty days
  joins the trailing week and the trailing day as a fixed, labelled window of its
  own, read from the same aggregate store over a parameter-free span and grouped by
  model alone. One native radio group chooses which of the three windows is on
  screen — the stylesheet shows exactly the checked panel, and the page still runs
  nothing. The week keeps the metric control over its four figures, the month
  publishes its totals, its own daily chart with the aligned table beside it, and
  its per-model rows, and the two published windows keep their figures, their
  labels, and their sources. No migration, configuration leaf, stored state, route,
  or query parameter is added.
- **The public statistics page publishes what each model carried.** Every model
  in the published week now carries its own token total and its share of the
  window's tokens, its cache-read and cache-write counters, its cache read
  share, and its mean upstream latency — figures the aggregate store already
  recorded and the week projection already allowed. A ranked leaderboard puts
  those figures above the complete rows, so a reader sees the shape of the
  traffic before the table, and a methodology block states on the page how
  every published figure is collected: which window it belongs to, where its
  source is, and how each ratio is defined. A model's tokens are its input
  plus its output tokens, and the cache counters are published beside that
  figure rather than inside it, because providers disagree about whether an
  input count already contains a cache read. The cache read share keeps its
  definition — cache reads over input plus cache reads — and is never called a
  hit rate. The two fixed windows, their labels, the metric control, the read
  budget, the cache, and the disclosure boundary are unchanged, and the page
  still loads nothing and runs nothing.

- **A model can now be read as growing or shrinking.** Each model in the
  published week carries the change in its token volume against the same
  seven-day window one period earlier, read from the same aggregate store.
  The comparison period is fixed: the seven days that end where the published
  week begins, so no visitor can move it and no request can widen it. The sign
  carries the direction, and a model with no traffic in the preceding period
  shows no change at all rather than a percentage of zero. The aggregates are
  flushed periodically, so the newest period is the less complete of the two
  and the figure is a direction rather than an exact number. The two published
  windows stay in force: no third window is published, and the metric
  control, the read budget, the cache, and the disclosure boundary are
  unchanged.

- **The public statistics page is interactive, and it runs no program.** A visitor can
  choose the metric on the trailing seven-day window - requests, errors, input tokens, or
  output tokens - and the page draws that metric over the seven days with the busiest models
  stacked. Each bucket reveals its own figures on a pointer hover or on a keyboard focus, a
  table beside the chart carries every published figure as text with the chart's buckets as
  rows and the chart's series as columns, the per-model leaderboard carries a share bar beside
  each published percentage, and hovering a table column or a legend entry emphasises that
  series in the chart. The control is a native radio group and the stylesheet shows exactly
  the checked panel, so the page still loads nothing and runs nothing: no script, no
  third-party asset, no web font, and no query parameter. The two fixed windows, their labels,
  their sources, their bounds, and the disclosure boundary are unchanged.

- **An operator can publish their own pages in Markdown.** The console at
  `/admin/site/pages` creates and edits pages whose body is Markdown, previews a
  draft as the public page it will become, and withdraws a page. A published page
  is served at `/site/pages/{slug}`, appears in the footer, and is listed in
  `/site/sitemap.xml`. The Markdown subset is closed and code-owned: raw HTML is
  escaped, a link destination must be an absolute `http`, `https`, or `mailto`
  address, a fragment, or a relative path, and an image keeps a same-origin path
  only. An operator page never shadows a fixed page and never joins the
  code-owned documentation index. A new table, `public_site_markdown_pages`, holds
  the pages, so the eight fixed pages and their `CHECK` constraint are untouched.
  A slug is the page's identity, so renaming a page is a different page.

- **A precision public surface, rebuilt for developers and for phones.** The public
  site now renders on quiet surfaces with hairline panels, rounded corners, and two
  raised elements, replacing the marquee ticker, the scanline texture, the bevels,
  the hard offset shadows, and the pixel-grid wallpaper. The brand mark is the only
  pixel accent left. The capabilities row, the request/response panel, the
  documentation layout, the pricing table, and the statistics chart were rebuilt to
  match, and every bundled theme projects into the same geometry. At phone widths
  the navigation, the hero, the tables, and the code blocks keep a 44px touch floor
  and the prose measure stays readable. The public surface is still server-rendered
  under `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`: no script,
  no third-party asset, no font request.

- **Administrator-issued invitations are a second operator-public member-intake
  option.** An operator can issue a single-use invitation to one address from the
  console, and the recipient becomes a member with the selected or default
  profile through the public acceptance page. Invitations require a usable
  `[email]` section and the declared public origin, are single-use, expiring,
  revocable, and bound to the invited address, and the credential is stored only
  as a selector and a digest. `public-invited` now accepts registration,
  invitations, or both, and the deployment guide documents the invitation
  lifecycle, the two intake arms, and the ingress caveat: an invitation link
  carries its credential in the query string, so an operator's ingress must not
  record query strings. No CLI invitation path was added.

- **A model priced at zero is usable, and a model with no price is refused.** A stored
  tariff revision marked free now admits a member who holds no plan allowance and no
  prepaid balance: the ledger hold is zero, the request settles at zero, and no posting
  is written. The operator's per-user and instance budget holds still record the
  projected cost, because the operator still pays the upstream. Free is an explicit
  zero price for one provider and model, never the absence of a price: under allowance
  accounting a model with no complete tariff row is refused with `409` and the stable
  code `model_not_priced`, before any request or attempt row is written and without the
  routing claim being consumed. That refusal is distinct from an insufficient balance —
  a member cannot fix it, it carries no top-up hint, and it is not a provider failure.
  The billing page now shows three states per provider and model — priced, free, and
  unpriced — so an unpriced model is never presented as a free one. No migration and no
  configuration leaf: the free marker already existed on the tariff revision.

- **Public-site mobile legibility.** Documentation facts keep API paths intact inside a
  bounded horizontal scroller, statistics chart labels retain their drawn size in a
  scrollable inline SVG, and the one-row navigation signals continuation while keyboard
  focus reveals clipped links. At phone widths the skip link, the brand wordmark, the
  footer links, the documentation chips, and the sign-in inputs and button grow to the
  44px touch floor the public surface already documents. Deployment documentation now
  distinguishes cookie-free content pages from registration pages, which set the
  sessionless double-submit CSRF cookie.

- **Discovery metadata, two discovery documents, and one declared origin.** A public page now
  states a meta description and, when the operator declared `[registration].base_url`, a
  canonical link plus the Open Graph and Twitter tags that accompany it — never from the
  request's `Host` header, which a proxy in front of the instance could poison.
  `/site/robots.txt` allows the public prefix and disallows the rest without naming the
  console, the API, or an asset route; `/site/sitemap.xml` lists each enabled stored page, the
  documentation index, and the six code-owned topics as absolute URLs, and answers `404` when
  no origin is declared rather than publishing a relative sitemap. Documentation and
  landing-page examples substitute the declared origin for a `{origin}` token instead of
  naming `https://gateway.example.com`, and a page whose operator supplied no favicon gets a
  code-owned same-origin icon, because `img-src 'self'` would refuse an embedded one. No
  migration and no new configuration leaf: the origin is the registration leaf that already
  exists.

- **A rollup-backed week beside a request-backed day on the public statistics page.**
  `/site/stats` now publishes two labelled windows instead of one. *Last 7 days* is aggregated
  from `usage_rollups` across every dimension except the model: request and error counts,
  input, output, cache-read, and cache-write tokens, a cache read share, output tokens per
  second, the distinct-model count, a daily series, and at most 25 per-model rows each carrying
  its share of the week. *Last 24 hours* keeps the request-backed success and error counts,
  average latency, and the median and 99th-percentile time to first token, because the aggregate
  store keeps sums rather than a distribution. Neither window is caller-controlled, neither
  projection selects a provider, an account, a cost, or a geography, and the cache share is
  defined as cache reads over input plus cache reads rather than as a hit rate. No migration, no
  configuration leaf, and no new route.

- **Console plan authoring and a pricing page built from real prices.** Plans are created and
  edited at `/admin/plans` through the same `CommercialPlanService`, validation, and audit rows
  (`plan.create`, `plan.update`) the CLI uses, so the browser and `eggpool users plan
  create|update` cannot drift, and the console's limit editor is the CLI's own limit grammar.
  `/site/pricing` publishes each listed plan's price, interval, and per-limit model scope,
  window, and request, token, concurrency, and spend caps — the spend cap worded as a usage cap,
  and never the plan's policy profile or enforcement mode — beside the active tariff's
  per-model input, output, cache-read, and cache-write prices. Rates omit the provider and
  publish the highest component with an upper-bound marker when providers disagree, because
  routing is load-based. Offers and prices are read per request, and there is no migration and
  no new configuration leaf: every published field already existed.

- **A code-owned public palette, type system, and reading rhythm.** The public site no longer
  inherits a palette designed for a dense console. An empty stored theme now renders a designed
  default (graphite canvas, one neutral ink, one rule, one accent), `console` is an explicit
  choice that follows `[dashboard].theme`, and a bundled theme name still renders that theme;
  a name that is none of those normalises to the default instead of to the console's. A
  theme-projected neutral is capped at 12% saturation, and a stored colour is never capped, so
  an operator's own palette is served as chosen. The stylesheet splits type by role — headlines
  in the UI sans stack, monospace only for code, labels, metrics, and navigation — and adds a
  band rhythm, a dedicated elevation tier capped at four raised elements per page, a visible
  focus ring, a skip link, 44px targets, and a single scrolling navigation row. The landing page
  is rebuilt around a raised hero and request example, a specification strip, the request-path
  pipeline, and the transparency section. Still script-free, still no third-party asset, still
  every animation inside `prefers-reduced-motion`.

- **The public site now follows the console's theme.** `[dashboard].theme` selects the palette
  for the console and the public site alike, and the public palette is derived from the theme's
  own tokens so every public text colour clears WCAG AA in every bundled theme. An operator's
  configured `primary_color` or `accent_color` still wins over the theme's, and the embedded
  navy-and-green defaults are retired in favour of the theme's colours. The console's own form
  controls are themed too, so the site editor no longer renders native white boxes on a dark
  theme.

- **Operator-stored public appearance and pixel design system.** Migration v80 adds nullable
  theme and color-role overrides to the existing `public_site_state` singleton. Operators use
  `/admin/site` to select a bundled public theme and edit the role colors; empty values inherit,
  and unreadable color seeds are adjusted through the same derivation as theme colors. The public
  pages read stored appearance per request, so changes need no restart. The landing page's
  code-owned pixel geometry is palette-driven and includes server-drawn SVG sprites, a technical
  request example, a request-path pipeline, and a transparency section. It runs no script, loads
  no third-party asset, and keeps CSS animation rules behind `prefers-reduced-motion`. Public
  statistics remain on `/site/stats` behind the existing read budget; the route set and `local`
  profile behavior are unchanged.

- **Public documentation and hourly traffic statistics.** Visitors on operator-public instances
  can browse six documentation topics from the landing page and public-site footer. The statistics
  page summarizes the fixed trailing 24 hours, says when its figures were generated, and charts
  hourly traffic by model. The landing page, documentation, and statistics pages also receive a
  visual refresh.

- **A public front door for operator-public instances.** Under `public-invited` or
  `public-paid`, `GET /` answers with the public home page for a visitor who is not a
  signed-in operator, and with the dashboard overview for a signed-in operator session, so the
  console stays where an operator expects it and a public instance can be inspected without a
  sign-in. A `local` instance is unchanged.

- **Console-editable public site and disclosure-safe public stats.** Migration v79
  creates the bounded public content store, default-off stats switch, and default-hidden plan
  listing flag. Administrators edit the fixed public pages and branding at `/admin/site`; the
  cached 24-hour stats projection publishes aggregate totals and per-model names and latency only.
- **Member-directed spend order and funding-source rate tiers.** Migration v78
  adds `auto` (the plan-first default), `plan_only`, and acknowledged
  `prepaid_first` to the member billing controls. Prepaid-first can expire after
  a chosen duration, while each admitted request settles using its snapshotted
  order. An exhausted plan under `plan_only` now returns `402` even when prepaid
  balance remains. Operators can designate a prepaid profile on the dashboard's
  Profiles page; the Reliability page shows a process-local counter when a rate
  source prediction disagrees with the admission split. The member billing writes
  themselves, including the new spend-order form, were previously refused to a
  signed-in member by the browser-session authorization check; that refusal is
  corrected.
- **Member rate tiers on policy profiles.** Migration v77 adds optional
  concurrency, requests-per-minute, and requested-tokens-per-second ceilings
  to member authorization profiles.
- **Prepaid balance and plan allowance as an append-only ledger.** Migration v75
  adds `billing_ledger_postings`, `billing_balance_cache`,
  `billing_account_settings`, `billing_plan_periods`,
  `billing_reservation_splits`, and the absolute grant columns on
  `commercial_plans`. A balance is the sum of immutable integer-microdollar
  postings in a `plan_allowance` or `prepaid` bucket, idempotent on
  `(source, bucket, kind)`; the cache is a read model maintained by a trigger in
  the same transaction, carries a `>= 0` floor, and is checked rather than
  repaired by reconciliation. With `[billing].allowance_accounting` on,
  admission snapshots a split before the request row exists, spends the
  allowance first and prepaid only with overflow enabled, and refuses an
  unfunded request with `402 insufficient_balance` and a top-up hint without
  consuming a provider attempt. Settlement debits exactly that snapshot and
  records a cost above it as a durable shortfall instead of a negative bucket;
  period expiry posts `-min(remaining, balance)` and never rolls over by
  default. Accounting is profile-independent, so `local` posts ledger rows and
  writes no settlement record.
- **Operator payment boundary and automatic top-up.** Migration v76 adds
  `billing_payment_consent`, `billing_topup_requests`, the auto-top-up columns,
  and a unique rail reference on plan periods. EggPool still holds no payment
  instrument, no cardholder datum, no processor credential, and no processor
  SDK: `POST /payments/credit` is the only door money enters, it is mounted
  only when `[payments]` carries a grant credential, it authorizes its own
  constant-time comparison, it is capped at 4 KiB with unknown fields denied,
  and it is idempotent on the operator's payment reference. A plan
  confirmation credits the plan's frozen quota, a top-up credits prepaid, and a
  signed 15-minute checkout link is a redirect that is never evidence of
  payment. Automatic top-up needs recorded consent for the current terms
  version, raises one request per threshold crossing keyed by the posting that
  crossed it, delivers it over the existing leased settlement loop with the same
  fixed retry ceiling, and disables itself on a terminal failure. Migration
  surfaces are `/admin/billing/grant`, `/admin/billing/adjustment`, and
  `/admin/billing/topup/reenable` for operators and a billing panel on
  `/my-account` for members. `[payments]` is inert when absent and every leaf is
  restart-required.
- **Commercial plans as durable policy bundles.** Migration v71 adds
  `commercial_plans`, `commercial_plan_limits`, and
  `user_plan_assignments`, and gives `user_budget_rules` a `source` and a
  `plan_id` so a plan-sourced rule and an ad-hoc rule may coexist for the
  same model and window. Assigning a plan materializes ordinary budget rules
  and a policy-profile assignment in one transaction, so admission keeps
  exactly one evaluator: a plan can only tighten an existing rule, never
  loosen it, and clearing a plan removes only the rows the plan created and
  restores the profile the plan overwrote. Re-assignment is versioned and
  audited, a stale operator action fails closed, and a plan that is still
  assigned cannot be deleted. `eggpool users plan` and a dashboard Plans
  page manage plans; the plan price and interval are display metadata and are
  never an invoice.
- **Public site surface and operator branding.** Under an operator-public deployment profile
  EggPool serves a landing page, a pricing page, and a sign-in entry point under `/site`,
  rendered from an immutable branding snapshot carried by the published runtime generation.
  The new `[public_site]` section carries the brand name, tagline, intro, pricing copy, two
  palette colors, two legal links, and an optional directory of operator images; it has no
  on/off switch, because the deployment profile is the switch, so a closed profile mounts no
  public route and reads no operator file. Operator assets are untrusted input: bare file names
  only, an allowlisted media type, a 512 KiB cap, and an immutable `nosniff` response with a
  `default-src 'none'` policy. A malformed optional asset falls back to the embedded default
  with one diagnostic; an asset directory the instance cannot honour fails the generation build.
  Every `public_site.*` key is restart-required.
- **Self-service registration with optional verification.** Under an
  operator-public deployment profile EggPool now serves five unauthenticated
  routes - `/site/register`, `/site/register/resend`, `/site/verify`,
  `/site/recover`, `/site/reset` - so a stranger can create an account without
  an administrator. Migration v72 adds `pending_registrations` and
  `email_tokens` with a stored verification override on `policy_state`, and v73
  rebuilds `security_events` to add `registration_throttled`,
  `verification_rejected`, and `recovery_throttled`. A verification link
  creates one `member`/`active` user with the default profile; with
  verification off the account is created immediately and no mail is attempted.
  Only a token selector and a SHA-256 digest are stored, a token is single-use,
  purpose-bound, and expiring, and recovery revokes sessions and personal
  credentials and bumps `auth_epoch`. Every route carries a sessionless
  double-submit CSRF cookie and a bounded per-address budget that answers
  `429` with `Retry-After`, and registration, resend, and recovery answer
  identically for known and unknown addresses. Mail goes out over plain SMTP
  from a new `[email]` section whose password is a configuration secret held
  only in memory; `[registration]` is inert under `local`, and
  `public-invited` now starts when its declarations hold and otherwise refuses
  with the named missing prerequisite. The admin page `/admin/registration`
  toggles verification and refuses to enable it without a working mailer; the
  stored choice applies to the next registration, while the configured baseline
  stays restart-required. A consumed `pending_registrations` row survives
  retention so recovery keeps resolving the member, an expired abandoned one is
  reclaimed, and `/site/register/resend` serves the form the pending page links
  to.
- **Billing metering and the settlement boundary.** Under `public-paid` only,
  every completed logical request with a tariff and reported usage now produces
  exactly one immutable settlement record: the opaque user id, the plan and its
  version when one applies, the tariff revision captured at admission, the five
  token counts, the four applied prices, an integer USD microdollar amount, an
  explicit free marker, and a UTC timestamp. Migration v74 adds
  `billing_tariff_state`, `billing_tariff_revisions`, `billing_settlements`,
  `billing_settlement_delivery`, and three nullable request columns. The insert
  rides the existing finalization transaction, so a charge is durable before any
  delivery is attempted, and `UNIQUE(request_id)` with
  `ON CONFLICT DO NOTHING` makes a repeated finalization a no-op. A count that
  is unknown for a component with a non-zero applied price makes the whole
  request unbillable instead of undercharging, and no amount is ever derived
  from `cost_microdollars`, a budget row, or a plan price. Delivery is an
  asynchronous HTTPS POST with a bearer credential from a new `[billing]`
  section, the settlement id as the idempotency key, capped exponential backoff
  from 30 seconds to 24 hours for at most 10 attempts or 7 days, and terminal
  failure on any other `4xx` or a `2xx` without a reference; a `409` is accepted
  as a duplicate. A terminal record always keeps the numeric status
  (`http_status_<status>`, `missing_reference_<status>`, or
  `http_unexpected_<status>`), so a rejection is diagnosable from the row alone.
  It runs as the eighth leased runtime task and never delays or fails a request.
  `/admin/billing` shows the tariff, the bounded settlement list, and the
  pending, delivered, failed, and unbillable counts; the unbillable count covers
  only requests that captured a tariff revision, so it stays zero under `local`
  and `public-invited`. The tariff page writes one revision with a
  compare-and-swap and trims both path ids before storing them, a failed record
  can be retried under its original id (`404` for an unknown id, `409` when the
  record is not failed), and `eggpool settlements export` streams the records as
  JSONL. `public-paid` now starts when its attestation and billing
  declarations hold and otherwise refuses with the named prerequisite, which
  retires `DeploymentProfileError::Unimplemented`; `local` and `public-invited`
  write no row and add no query to their request path.
- **Upstream redistribution attestation is retired.** Operator-public profiles
  require at least one enabled upstream account; redistribution attestation is
  not an eligibility requirement. `redistribution_approved` is a retired key,
  tolerated and ignored for 0.9.0, and rejected from 0.9.1. Operators remain
  responsible for compliance with upstream terms.
- **Deployment profile selection.** An additive `[deployment]` section names
  the deployment posture. `profile = "local"` is the default and the posture
  every existing installation already runs; `public-invited` and `public-paid`
  are recognised so a deployment can state its intent, and both are refused at
  startup and by `eggpool check-config` as not implemented in this release
  rather than silently running as `local`. An unrecognised value is rejected
  with the accepted set. The profile is resolved at load and again when a
  runtime generation is built, is restart-required, and is printed by
  `eggpool check-config`.
- **Anchored budget windows.** Migration v70 widens the window vocabulary to
  `day`, `five_hour`, `week`, and `month` on the per-user and instance budget
  rules, usage, and audit tables; adds `user_budget_periods` and
  `instance_budget_periods`; and records nullable `five_hour_start` and
  `week_start` on both reservation tables. A five-hour period starts at the
  first admitted request and the next admission after it ends opens a new one,
  while a weekly period keeps a stable phase advanced in whole weeks, so
  neither window is a rolling average. `--window` and both admin forms accept
  all four values, and `/api/user-budget` reports the period start, showing
  `(not started)` until an anchored rule admits its first request. Periods are
  keyed per user and window so a model-scoped and a global rule share one
  period instead of splitting a window the global cap must sum across.
- **Operator routing policy.** Migration v69 adds a durable policy overlay for
  the discovery exposure mode, per-provider-model enablement, and model
  metadata overrides, with a revision-triggered immutable request snapshot.
  Disables are enforced in eligibility, separate mode advertises
  provider-qualified ids, and `/routing/policy` provides audited admin
  controls. Reverting an override deletes the row and restores the inherited
  value. An installation with no policy rows behaves exactly as before.

- **The public statistics page accepts a bounded, caller-chosen period.** A
  visitor selects one trailing window from the code-owned set `1h`, `6h`,
  `12h`, `24h`, `2d`, `7d`, `14d`, or `30d` using a native select in a plain
  GET form. With no `period` parameter the page uses `7d`; an empty, malformed,
  unknown, or out-of-range value returns `400`, publishes no figure, and is
  never coerced to the default. Periods through 24 hours use request rows and
  an hourly series, while longer periods use flushed aggregates and a daily
  series, chosen by span alone. The period is the only caller-controlled input
  on this page. The cache is keyed by period, with its sixty-second lifetime
  and single-flight refresh unchanged; the per-peer budget remains sixty
  admissions per sixty seconds, the busiest-model bound remains 25, and the
  page still runs no program or loads a script, third-party asset, or web font.

- **The public statistics page publishes bounded disclosure panels.** The
  unique-member count covers the trailing 24 hours, excludes shared-key
  traffic without a member identity, and is withheld with a reason below five
  distinct members. Weekly retention covers a trailing 30-day window whose
  cohort is its first seven days; it states the cohort size and window and
  counts cohort members who make a later request in that same window. It is
  withheld below five cohort members. Provider share covers the selected
  period only for `2d`, `7d`, `14d`, and `30d`; providers below one percent
  of requests join *Other providers*, while exactly one percent may be named.
  Geography covers selected request-backed periods only, at country
  granularity, with countries below five requests joined as *Other countries*.
  Author share uses mapped models for the selected period, with unmapped models
  in one *Unmapped models* row. The provider identifier is selected by exactly
  one query and member identity by exactly two. No cost-per-session figure is
  published.

- **Public author attribution is operator-configured, never inferred.** The
  `[public_stats].model_authors` configuration mapping assigns a model to an
  author and is applied when the page is rendered. A missing mapping stays in
  *Unmapped models*; an author is never derived from a model identifier,
  provider, or catalogue metadata. The mapping changes attribution only and
  does not expand what traffic the public page publishes.

- **The public statistics page distinguishes exact and estimated first-token
  percentiles.** The request-backed trailing 24-hour window keeps exact p50 and
  p99 time-to-first-token. The trailing 30-day window reports estimated p50 and
  p99 from the flushed histogram and states its widest finite bucket (5,000 ms)
  as the resolution. A figure read from a bounded band is that band's upper
  bound, so the true value lies at or below it; a quantile whose observations
  fall in the histogram's open-ended band has no upper bound, so its figure is
  published as a lower bound and marked as one, and the resolution does not
  bound it. The two windows have separate headings and are never blended; an
  empty thirty-day histogram produces neither percentile and names the absence
  as the reason. The aggregate distribution does not change the request-backed
  exact result.

- **Third-party benchmark scores have a separate public panel.** Each score
  names its producing party and the age of its observation, and the page states
  that a third party's evaluation is not a measurement of this instance's
  traffic. Scores do not appear inside traffic figures, and a model whose
  operator hid benchmark sources publishes none. The page's read budget and
  script-free surface remain unchanged.

- **The public site serves bounded model and comparison pages.**
  `GET /site/models/{model_id}` is available only for a model in both the
  published trailing-week leaderboard and the current catalogue; an unknown
  identifier receives the uniform not-found response and is not reflected.
  `GET /site/models/compare` compares the two busiest published trailing-week
  models, with the pair chosen by the server and no query parameter to select
  another pair. Both routes exist only under an operator-public deployment
  profile and reuse the existing disclosure limits.

- **Concurrency caps wait briefly and then overflow to another candidate.**
  Operators can now cap concurrent upstream work per provider, per
  provider-model pair, and per account from the routing policy page
  (`/routing/policy`), with a bounded queue and a wait budget for each cap.
  Every applicable cap intersects; an absent row inherits uncapped, and a
  disabled row or a zero cap contributes no permit. A request acquires every
  applicable permit synchronously with its selection claim, in one canonical
  order, and a request that meets a full cap waits outside the selection
  lock and outside any claim for at most the smallest wait budget before it
  is excluded for that attempt and another eligible candidate is selected.
  A full queue or a zero wait budget overflows immediately, and a queue
  wait delays the old generation's retirement by at most the wait budget.
  The registry is process-owned: caps bound one serving process, are not
  shared across nodes, and add no cross-process coordination or adaptive
  capping. `GET /api/status` and `eggpool runtime-status --json` report
  active permits, the observed maximum, queue depth, wait distribution, and
  overflow counts per key. Migration 90 adds the `capacity_policy` table
  (PostgreSQL 091); no configuration leaf or public protocol shape
  changes.

### Changed

- **PostgreSQL TLS and startup fail closed.** TCP connections require
  `sslmode=require` and a server certificate chaining to the bundled WebPKI
  roots; `disable`, `prefer`, and the unspecified/default mode are refused.
  `sslmode=disable` is accepted only for a Unix socket. The CLI validates and
  migrates the database before listener bind, and server paths migrate before
  coordination and background-task setup; schema or migration failure stops
  startup without a SQLite fallback.
- **Payment replay and settlement respect account and hold scope.** Replay keys
  are scoped by account and purpose, so an operator reference can be reused
  independently across accounts and between top-up and plan grant. A request
  settles only against an active, unexpired split; expired holds do not count
  toward user or instance budgets.
- **`database.worker_threads` is retired, and the documents stop promising a
  read-only stats connection the instance never had.** The leaf was parsed,
  validated, classified as restart-required, and documented as "Read-only
  stats DB connections", but no runtime code read it: the instance has one
  connection, one serialized SQLite gate, and one worker, which the console's
  runtime page already reports as the "Stats DB" card. The leaf, its default,
  its reload row, its operator-template entries, and every operator passage that
  described it are gone. The loader still accepts the key for the 0.9.0 release
  so an existing operator file keeps loading, ignores the value, and reports the
  key once at startup and on `eggpool check-config` together with the 0.9.1
  release in which the key stops being accepted. The storage topology did not
  move: one connection, one serialized gate, one worker.
- **A retention tick retires the rows it was told to retire, and the console
  says whether it kept up.** `[metrics].cleanup_max_rows_per_pass` was parsed,
  validated, and classified as restart-required, and no runtime code read it:
  the operator-facing size of a retention pass did nothing, and the
  effective size came from the maintenance budget instead, so an instance
  whose history grew faster than four bounded batches could retire grew
  without bound. A tick now carries a row target and stops when it reaches
  the target, when the eligible set is empty, or when the maintenance time
  budget elapses; the target raises the batch count so one batch stays small
  and the time budget stays the real bound. The request selection is ordered
  by `started_at` rather than by the row identifier, so it rides the index
  that already exists and retires the genuinely oldest history first. The
  runtime page gains three cards — the rows the last tick retired, the
  oldest request still retained, and whether the tick stopped on a bound
  rather than on an empty eligible set — and the oldest retained request is
  an indexed `LIMIT 1` lookup, never a count. What is retained and for how
  long is unchanged: a pending request, a request that still holds an
  active reservation, and a consumed registration row are still never
  selected.
- **A managed request reads its admission facts in two acquisitions instead of
  four.** The access state, the member policy's revision, the routing policy's
  revision, and the funding-source facts were four separate gate acquisitions,
  serialized behind the single SQLite worker against every console, public-site,
  statistics, and maintenance read on the instance. The access state now rides
  with the personal credential, and the three policy and funding facts ride
  together, because each fact's owner keeps its own statement and the
  composition holds none. Nothing is cached across requests: the revision
  probes stay, so a policy revision committed while the instance is serving is
  observed by the next request, and a cached snapshot that carries the probed
  revision is served while a moved revision falls back to the owner's own
  rebuild. No denial, budget hold, scope refusal, epoch mismatch, or policy
  outcome changed, the credential keeps its own throttle and failure
  bookkeeping, and the single connection, the single gate, and the WAL mode
  are untouched.
- **The public model pages, the comparison, and the statistics page read like the
  reference guide.** A model page now leads with the way back to the directory, the
  model's name, and its author; a fact's value leads its row, its label stays a
  label, and its class and definition stay quiet beside it; an unknown value is set
  apart from a published one, while a model this instance does not price is not
  published as an unknown model. The metric tiles read as one strip divided by
  hairlines rather than four isolated boxes, the statistics page leads with a
  display title and a dated freshness stamp, and its sections sit beside one
  another instead of inside a card that nested them. The fact, benchmark, and
  directory tables scroll inside their card on a phone rather than crushing a
  column. A note reads at the reading measure rather than the card's width, and a
  column label reads as one word: the table scrolls rather than breaking a label
  in two. No published figure, window, section, route, query, palette role, font,
  or program changed, and the surface stays script-free.
- **The public statistics page and the model pages are drawn in the reference
  guide's graphical language.** The statistics page's traffic chart now draws
  dense columns whose bucket labels sit across the top of the plot, on a
  vertical scale chosen so the columns fill it, with the series legend read
  as a row of chips. The model page publishes the model's own daily traffic
  as a smooth area over a raw daily strip on a dashed baseline, with the days
  along the bottom and an aligned table of the same figures beside it; a model
  whose published window holds no daily row states that instead of drawing an
  empty chart. The statistics, model, directory, and comparison pages now
  separate their sections with a hairline and head each one with a title and
  one sentence over a dotted rule. No published figure, window, section,
  route, query, palette role, font, or program changed, and the surface stays
  script-free.
- **The public statistics page's methodology says it in one sentence each.**
  The methodology block still defines every published figure, but each definition
  is now a single sentence: the windows say which stores they read and that no
  request can move one, the token figure says where the cache counters sit
  beside it, and the change against the preceding week says what a model with
  no earlier traffic shows. A tooling guard keeps the rule, so a later definition
  cannot grow back into an essay. The block publishes no figure of its own, and
  the figures, the windows, the disclosure boundary, the read budget, the
  cache, and the script-free surface are unchanged.
- **An operator-public instance states its ingress truth at startup.** A `public-paid`
  instance now refuses to start without a declared public origin and names the
  configuration leaf that is missing; that origin is the registration base URL which
  already exists, not a new server leaf, and the listen socket is unchanged. The
  startup report states the operator-public listener posture without naming a proxy, a
  credential, or a model. The canonical link, the social tags, the robots document, and
  the sitemap continue to use the declared origin rather than the request's `Host`
  header.
- **A member on an operator-public instance is metered even when their tier is empty.**
  A public non-administrator whose selected plan or prepaid rate tier is wholly empty
  now receives the code-owned defaults of two concurrent requests, thirty requests per
  minute, and twenty thousand tokens per second, resolved in the admission snapshot
  before the body is read. An explicit tier, an administrator, and a local instance are
  unchanged, and the funding-source selection a member's preference controls is
  untouched.

- **Agent model IDs follow the routing-policy exposure mode.** Consolidated
  mode gives Codex and OpenCode canonical model IDs; separate mode gives one
  `model/provider` ID per enabled pair. Existing client files may converge to
  the matching shape on the next `--sync`.
- **CLI self-description is provider-neutral.** The command's `--about` line now
  describes EggPool as a self-hosted router that combines authorized LLM
  provider accounts instead of naming one subscription product. The bundled
  `opencode-go` provider identity, its profile asset, and its reviewed
  model-wire hints are unchanged.

### Fixed

- **A valid cached Anthropic stream failed as a malformed provider event, and a provider that reports no cache counter lost its token total.** The streaming usage validation required the reported prompt count to contain the cache read. That holds for the OpenAI-family and Gemini reports and does not hold for Anthropic, whose reported input count already excludes the cache read, so a cache-heavy Anthropic response failed the whole stream before any client byte was produced while the finite path accepted the same traffic. The canonical derivation also zipped the prompt size with the cache read, so an unreported cache counter erased the prompt size and the total with it and the client-facing payload lost a total the pre-correction code published. The Anthropic arm now applies the Anthropic rule, the OpenAI-family and Gemini arms keep their containment check, and one total-token rule is stated in the wire kernel and read by the finite decoder, the streaming decoder, the outbound projection, and the persisted reported total.
- **The console published a second cache-read share under a hit-rate label.** The cache page read the shared canonical projection, but the per-account and per-model tables computed their own ratio in SQL with the cache write inside the denominator and the overview card derived a third ratio in Rust, so one installation showed a different figure on each surface, and the overview card named a share a hit rate that ADR-0037 forbids. Every console surface now reads one canonical share over the canonical prompt size, the uncached input plus the cache read; the cache write is not part of that denominator, no surface calls the share a hit rate and the cache-observability payload no longer carries the always-null `provider_cache_hit_rate` key, the pre-change-row boundary is stated in one sentence on both console surfaces that publish the share, and the published public figure is unchanged.
- **The operator's cost re-pricing priced every stored row under the current token convention.** A row written before that convention has no uncached input at all: its stored input count is the provider's prompt count, which contains the tokens the provider served from cache. A re-pricing run therefore billed those cached tokens twice and wrote the wrong amount back to the ledger, and no operator surface said which convention the reported total covered. One pure per-row decision now prices each OpenAI-family or Gemini row under the convention its counters were written with, an Anthropic-shaped row is never reduced, missing or inconsistent facts default to the canonical uncached input, the re-pricing summary reports how many rows were priced under each convention, and the operator command states the boundary of the figure it reports.
- **A milestone could be named by a number that belonged to another
  subsystem, and a closure record could claim more than its evidence
  supported.** One implementation commit was described by a range that named
  three milestones across three subsystems, and the coordinator-lifecycle
  milestone was called by a number that names a milestone in another
  subsystem, so a reader could not tell which milestone a sentence was
  about. Two closure records also claimed that a behaviour was unchanged
  where the same commit had changed it, and that the console published one
  shared projection where it published three different ratios. A milestone is
  now identified by its subsystem and its local number: a bare `M<NNN>` is
  valid only inside the document that owns that milestone, and a
  cross-reference names the subsystem it points at. The four planning
  templates and the plan skill state the form, the audited records state
  what their evidence shows, and two guards keep both true — one resolves
  every milestone reference against the subsystem it is used in, and one
  rejects a closed closure record that carries an unresolved high or
  critical finding or that names an open corrective plan. The historical
  cross-subsystem references that predate the convention are carried in the
  guard's own grandfathered list and are recorded as an open sweep item.
- **A full claim book stopped routing, and a poisoned affinity state could
  strand a flight.** A claim book that reached its 4,096-record cap pruned
  nothing and refused every later selection, and it reported that refusal as
  a poisoned mutex rather than as capacity. The pruner and the publish guard
  now share one threshold, so a book at the cap reclaims what is releasable
  before it refuses, and a book with nothing releasable reports a distinct
  capacity exhaustion instead of the poison outcome. The flight guard now
  releases the flight it owns under a poisoned affinity state, matching the
  module's other lock sites. The cap, the retention policy, the claim
  lifecycle vocabulary, and the pending-claim protocol are unchanged. The
  exported `ClaimError` enum gains a `CapacityExhausted` variant, so an
  external embedder that matches it exhaustively must add an arm; no
  in-repo code matches it exhaustively and the HTTP surface does not expose
  it.

- **One token-accounting convention now feeds quota, settlement, the published
  cache-read share, and the console telemetry.** The canonical usage type
  stated no convention, so a provider's cached prompt was counted twice by
  quota and billed at both the input price and the cache-read price, while
  another provider's cache read was counted once as ordinary input and never
  at the cache-read price. The convention is now stated once in the wire
  kernel and derived once, and every consumer reads that one derivation. A
  transcoded response carries the target protocol's own counters. Rows
  written before the change keep the counters they were written with, so a
  mixed historical window understates the published share for those rows. No
  migration, configuration leaf, tariff, or price changed.

- **A provider's content-coding claim could reach a client beside a body the
  transport cannot decode.** The response path removed the claim from the
  header while leaving the encoded body untouched, and the request path
  accepted a body declaring a coding the pinned transport does not decode. A
  request declaring a non-identity coding is now refused before any provider
  attempt, and a provider response declaring one fails before its body is
  read or before a stream is committed. Native responses stay byte-identical,
  and the existing header filtering and the streaming commit point are
  unchanged.

- **The newest day of the published week could not be highlighted, and the
  aligned table's total could not be reconciled with the window.** The
  chart-to-table cross-highlight stopped at the seventh daily bucket, while a
  seven-day week grouped by UTC date can carry eight, so the newest column —
  the one a visitor reaches first — emphasised no row. The aligned table's
  Total column sums the published series, whose model set is bounded, so
  above that bound it could not agree with the week's own figures. The
  cross-highlight now covers every bucket the week can produce, and the
  table's caption states which models its rows and Total column cover. The
  two fixed windows, their labels, their sources, the read budget, the cache,
  and the disclosure boundary are unchanged.

- **A live author-map correction now appears on the next public statistics request.**
  The period projection cache carries the exact model-to-author mapping used to
  compute each entry, so a changed mapping misses the prior projection even when
  its refresh finishes after the change. Unchanged mappings still reuse their
  cache entry; the 60-second lifetime, per-period single flight, and bounded
  period slots are unchanged.

- **A replayed plan grant could report success for a different amount.** The plan-grant
  handler dropped the confirmation's amount before the idempotency lookup, so a replay
  carrying the same payment reference with a different amount was answered as a replay
  rather than refused. The replayed grant is now compared with the persisted plan-period
  price, and a mismatch is refused as a conflict. A genuine replay of the same grant is
  still reported as a replay.
- **An empty day window made the public statistics page unreadable.** The totals query
  read the day window's median and 99th-percentile time to first token through
  non-nullable columns, so a 24-hour window with no request rows returned NULL instead
  of a number and the page failed to render. An empty window now renders zeroed day
  totals beside the rollup-backed week and is not presented as an unavailable
  projection; a genuine database failure still renders the unavailable note.

- **A weekly budget period could not advance.** The statement that computes the
  next seven-day boundary built its SQLite modifier without parenthesizing the
  offset, so the `||` concatenation bound tighter than the multiplication, the
  `' seconds'` unit was folded into the product, and `datetime()` received a
  bare number it rejects. It returned NULL, so the first admission after a
  weekly period ended failed instead of starting the next period. The offset is
  now parenthesized and the reset is covered by a boundary test.
- **Routing policy now holds on every request path and in separate-mode
  discovery.** Separate mode advertised no real provider-model pairs because
  the discovery projection read the catalog's pair tuple in the wrong order;
  the admin datalists were swapped the same way. The compact endpoint and the
  selector's internal dispatch never captured the request snapshot, so a
  configured disable did not apply to remote compaction and an unreadable
  policy store did not fail them closed. The routing-policy metadata table now
  shows the stored input-token override, the effective upstream limit, and its
  source tag, and reports a row the catalog does not know as orphaned.

## [0.8.3] - 2026-10-30

### Changed

- **Release documentation now reflects the shipped managed runtime.** The
  canonical `README.md` documents managed multi-user access (per-user personal
  tokens, exact model-access policies, durable per-user and instance budgets,
  browser-session admin) alongside the existing Chat Completions, stateless
  Responses, and Anthropic Messages paths. All documentation links in the
  canonical readme use absolute
  `https://github.com/eggstack/eggpool/blob/main/...` targets so the same
  readme renders correctly on GitHub, crates.io, and PyPI.
- **PyPI and crates.io user-facing documentation now track the canonical
  readme.** `packaging/pypi/README.md` carries the full canonical readme
  (previously a short standalone summary), and the published crate readme is
  the repository-root readme (the 0.8.2 crates.io rendering predated the
  `readme = "../README.md"` pointer and showed development artifacts). Crate
  and wheel descriptions now name the OpenAI/Anthropic-compatible surfaces
  with managed multi-user access.
- **Use guides describe the managed identity cutover consistently.**
  `README.md`, deployment, agent configuration, API, and CLI references agree:
  new databases create the initial administrator during `onboard`, members
  authenticate inference with per-user personal tokens, the shared server key
  is legacy-only and stops working after identity initialization, and browser
  sessions own the dashboard/admin surface.

## [0.8.2] - 2026-10-09

### Fixed

- **The `default` theme no longer renders an unstyled dashboard.** `default` is
  the first entry in the theme picker but had no palette of its own, so
  `/static/theme.css?theme=default` served an empty stylesheet. Because
  `dashboard.css` declares no custom properties itself, every `var()` went
  invalid: panels lost their backgrounds, borders and status colors collapsed,
  and the `.egg-background` watermark fell back to the SVG initial fill and
  painted a solid shape over the page. `default` is now an alias for the
  configured default theme, and an unrecognised theme name resolves to it
  rather than to an empty body.

- **The Runtime and Traces pages are no longer navigation dead ends.** The page
  shell substituted sentinel period values (`runtime`, `recent`) for those two
  views and used them to build the navigation links, the brand link, the theme
  form, and the Traces limit form. Every one of those targets rejected the value
  and answered `400 {"detail":"Invalid period"}`, so all thirteen nav links, the
  logo, the theme selector, and the Traces "Apply" button were dead. The shell
  now always carries a canonical period.

- **The footer no longer advertises polling that does not happen.** Every page
  printed `auto-refresh 15s`, but only Overview, Runtime, and Cache ever
  received the refresh script. The claim is now emitted only where the script is,
  and the interval comes from `dashboard.refresh_interval_s` instead of a
  hardcoded `15`, so the Runtime and Cache pages honour the configured value.

- **The Timeseries filter controls now do something.** The six rendered
  controls (bucket, group by, metric, limit, account, model) were ignored
  server-side — submitting them produced a byte-identical page — while the
  client script suppressed the form submit and refreshed only the chart, so the
  chart showed the new grouping while both tables kept the old rows and the URL
  carried no filters. The route now normalizes and honors the controls, the
  selects, canvas, and heading render from the projection that was actually
  built, submitting navigates, and the period selector carries the active
  filters across.

- **The Events and Bandwidth filter selects are no longer inert.** Both forms
  carried a `data-auto-submit` select but no period selector, and their only
  submit control lived inside `<noscript>`, so with scripting enabled changing
  the select did nothing. Those forms now submit on change.

- **"First-attempt success" measures first attempts.** The card divided total
  successes by total attempts, so a request that failed twice and then succeeded
  on its third try counted as a first-attempt success — contradicting the card's
  own tooltip. Both the Overview and Reliability views now use the `initial`
  attempt bucket, and show `—` when the period has no first attempts.

- **Missing latency is no longer reported as `0.0 ms`.** Time-to-first-byte and
  the P50/P99 percentiles are undefined without streamed requests, but the
  summary coalesced "none" to zero, so a quiet period rendered as an
  instant-looking `Avg TTFT 0.0 ms / P50 0.0 ms · P99 0.0 ms`. The card now
  shows `—` and says there were no streamed requests.

- **The Overview cache-hit card is no longer permanently `—`.** It was a
  hardcoded placeholder with a subtext promising an estimate. It now computes
  cache reads as a share of total input, and its label, subtext, and tooltip all
  describe that summary-level figure and point at the Cache page for the
  protocol-aware rate.

- **The Reliability pending subtext no longer asserts `stale 0`
  unconditionally.** It now matches the Overview branch, which reports the stale
  count only when there are no pending requests.

- **The Models page no longer exposes an internal field name.** An empty
  catalog, and the empty-list branch, printed
  ``Check `app.state.model_info` and server logs`` — Python-era vocabulary in
  the Rust runtime. The empty-list branch also blamed the catalog service even
  when filters simply matched nothing; it now uses the computed warning.

- **Sparse models no longer keep non-sparse styling.** A `match` that assigned
  the status pill class to itself meant a sparse model still rendered the
  `fresh` pill while its label read `fresh (sparse)`.

- **A double-escaped entity no longer prints as literal text.** The Reliability
  pending-window note rendered `&amp;gt;`, which the browser decoded once and
  displayed as the characters `&gt;`.

- **The Timeseries page had two panels with the same heading.** The grouped
  detail table is now labelled distinctly from the chart panel.

- **Heatmap tooltips can no longer report the wrong date.** The pixel-sized
  overlay grid was pinned to unscaled coordinates while the SVG scaled down with
  `max-width: 100%`, so below roughly 480px every hitbox drifted off its cell and
  the most recent weeks overflowed the container. The heatmap now scrolls as a
  unit instead of scaling, keeping the registration exact at any width.

- **Tooltips inside scrolling tables are no longer clipped.** A scroll container
  cannot let an absolutely positioned tooltip escape vertically, so tooltips
  anchored above a cell were cut off with no way to scroll to them. They now
  render over their own row.

- **The topbar no longer spends three rows on desktop.** Thirteen uppercase nav
  links, the theme picker, and the reload button need roughly 1710px at the
  default metrics, so the bar wrapped to brand / links / theme+reload and pushed
  the whole page down before any content appeared. At 1280px and above the
  group now holds a single row: the brand shrinks to its text, the link row
  stops wrapping, and the theme `<select>` — which sizes itself to its longest
  option ("black but with important highlights") — is capped and ellipsised
  instead. Between 1280px and 1366px the group wraps as a unit, but the reload
  button is never orphaned on a line of its own. Phone and tablet layouts are
  unchanged: below 761px the nav is still behind the burger, which carries the
  theme picker in its dropdown.

- **The mobile nav dropdown now fits the screen it opens on.** Thirteen links
  at a 44px tap height plus the theme picker stack to ~694px, which is taller
  than a typical phone viewport, and the picker — the control an operator most
  wants on a phone — sat last, below the fold. The dropdown is now capped to
  the space below the sticky topbar (`dvh`, with a `vh` fallback) and scrolls,
  with `overscroll-behavior: contain` so scrolling the menu no longer chains
  to the page behind it. Capping the height also exposed a latent bug: the
  menu inherited `flex-wrap: wrap` from the desktop rule, which in a
  `flex-direction: column` container means *wrap into a new column beside* the
  last item that fit — so the theme picker was laid out next to the links
  rather than under them, and clipped. The mobile menu now sets
  `flex-wrap: nowrap` and the picker spans the dropdown's full width.

- **The "show disabled accounts" pill is a real tap target on phones.** Its
  0.3rem vertical padding on 0.85rem text rendered a ~31px control, under the
  44px a fingertip needs; it now carries a 44px minimum height below 761px
  without changing its appearance on wider viewports.

- **Theme page and card surfaces are forced opaque.** A theme-supplied alpha
  channel on a consumed background key (for example `plum`'s `#27273DE2`) let
  the canvas show through the page and card fills.

- **`prefers-reduced-motion` now covers more than tooltips.** The infinite chart
  spinner, the burger's bar-to-X morph, and the disabled-account toggle
  transitions are gated too.

- **SSE keep-alive frames no longer abort a stream.** An empty `data` buffer
  (the common provider heartbeat `data:\n\n`) is now a no-op frame instead of
  a malformed-event abort, in both the public decoder and native observation.

- **`[DONE]` agreement between the decoder and the terminal observer.** The
  sentinel is trimmed in one shared helper, so a payload such as
  `data: [DONE] ` is classified as a terminal instead of aborting the stream in
  the decoder before the observer could see it.

- **The effect ledger no longer fails closed at capacity.** After
  `DEFAULT_EFFECT_LEDGER_CAPACITY` classifications a long-running server
  stopped applying failure effects for every later attempt, stranding pending
  rows, reservations, and routing claims. The oldest classification is now
  evicted instead.

- **A forwarded provider terminal ends the stream.** A streamed
  `response.completed` / `response.incomplete` / `response.failed` (or the
  `[DONE]`-equivalent) that has already been forwarded downstream now closes the
  stream, so a provider that holds the socket open no longer turns a complete
  delivery into a midstream failure and a health penalty. A stream that already
  skipped a malformed chunk is still classified by EOF.

- **Terminal model withdrawals survive a timed disable.** A timed model
  disable no longer erases an authoritative withdrawal for the same key.

- **A success no longer clears a live account cooldown**, and configured
  per-account `weight` and window `*_offset_microdollars` now reach the quota
  estimator, so `local_quota_mode = "hard_cap"` compares against the same
  default capacities the scorer uses.

- **Atomic durability fixes.** The SQLite gate is held until a
  `Drop`-initiated `ROLLBACK` completes; `backup`/`deploy` atomic writers fsync
  the parent directory after rename and apply file mode before it; a release of
  a quota reservation is all-or-nothing across all three counters; a task-spec
  diff commits all-or-nothing; and a `PostCommit` publication interruption
  resumes the local claim conversion instead of stranding a durable `pending`
  row.

- **Permanent finalization errors are surfaced directly** instead of being
  retried three times and reported as `RetryExhausted`, finalization dropped
  outside a runtime context is now logged rather than silently lost, and
  generation-close/negotiation waits register their interest before testing the
  condition, closing a lost-wakeup window.

- **Bound retirement.** A generation whose leases never drain can no longer
  consume a retirement slot forever, and a per-request `retire_slot` drain is
  bounded by the retirement deadline.

- **Smaller correctness and hygiene fixes.** The streaming body-task registry
  releases its entry on panic; a terminal translation failure is no longer
  reported as an upstream transport error; mirrored provider
  `reasoning_content`/`refusal` fields are not decoded twice; explicit `null`
  reasoning fields decode as absent; output-token presence covers every
  accepted spelling; a multi-byte `x-request-id` truncates on a char boundary;
  health timestamps round-trip exactly; reload diagnostics always derive the
  secret flag from the path; clipboard helpers reap their children and never
  resolve a helper from the current directory; affinity eviction always makes
  progress; and the tooling workspace states its Python floor explicitly.

- **A start or reload no longer withdraws models it does not know about.**
  Building a generation hydrated every durable `models` row into the shared
  catalog through an authoritative single-model update, which is destructive by
  design: each row withdrew the account's other models and the next persist
  tick deleted them from SQLite, rewriting historical usage to `__deprecated__`.
  An account with several catalog models was reduced to whichever row was
  seeded last, on every start, reload, and generation swap. Durable rows are
  stored knowledge rather than a live observation, so they now seed
  additively and record no freshness.

- **A refused finalization no longer leaks its selection claim.** The
  supervisor takes its command by value, so a command it refused — most often
  the bounded job queue at capacity — was dropped with its claim still held.
  `SelectionClaim` has no `Drop` side effects, so the account's active-request
  count stayed consumed for the life of the process, permanently shrinking the
  concurrency slots routing could select until a restart. Refused commands now
  release the claim exactly as terminal convergence does, as do the two
  drop-outside-a-runtime paths that abandon an unreconciled attempt.

- **A provider's `Retry-After` now sizes the rate-limit cooldown.** The
  classifier parsed the header and consumed the hint, but nothing ever put one
  on the observation, so every `429` fell back to no cooldown at all: the
  exhausted account was re-selected on the next attempt and the retry policy's
  own growth took over. The provider's hint is now read from the response
  headers and bounded by `max_retry_after`; absent, malformed, and elapsed
  values leave the fixed policy in charge.

- **A client's `Accept-Encoding` no longer reaches the provider.** The pinned
  transport has no compiled-in decoder and only advertises codings it can
  decode, but the client's content-coding preference was forwarded verbatim —
  the only way a provider was asked for a body EggPool cannot decode, while
  the response path strips `content-encoding` and leaves the client to parse
  compressed bytes as its documented format. Content coding is request-local
  negotiation and is now treated like `content-length`.

- **A streamed request no longer counts its first chunk twice.** First-byte
  prefetching parks the first provider chunk in `pending_raw` while the active
  stream already started at the prefetched length, so the chunk was counted
  again when it was pulled through the normal decode path and every streamed
  request over-reported upstream bandwidth by the size of its first chunk.

- **A blank dashboard filter no longer reads as an empty result.** The filter
  forms submit their `(any account)` and `(any model)` options as empty values,
  which deserialize to `Some("")`. The SQL guards read
  `?N IS NULL OR column = ?N`, so a blank value skipped the `IS NULL`
  short-circuit and matched nothing: the Timeseries page reported "no
  requests" for a filter nobody had set, and the same blank broke its API.
  Blank is now normalized to absent at the query boundary.

- **The `/bandwidth` account select filters the page.** The select was
  rendered and read by nothing, so submitting it produced a byte-identical
  page while looking live. The page now scopes its received/emitted totals to
  the submitted account and marks the current selection; the 180-day heatmap is
  an all-account rollup with no account dimension and now says so.

- **Body-limit rejections answer with the client's error envelope.** The
  over-limit `Content-Length` and streamed-body rejections returned a bare
  `{"detail": …}` body on every surface, so a Messages client received a shape
  its SDK cannot parse and no `error.type` to handle programmatically. They
  now use the same surface-shaped envelope as every other endpoint error.

- **The dashboard parity report attributes each divergence to its own file.**
  Every diverging static asset carried the same correction reason, so a second
  divergence was reported with the first file's explanation. Reasons are now
  recorded per path, and an unrecorded or stale divergence fails loudly
  instead of being mislabelled.

- **A client that leaves mid-stream no longer loses the provider's token
  usage.** The stream decoder already folds bounded terminal/usage facts while
  it owns the connection, but the finalization payload only read them from the
  `Drop` panic path. `complete()` cleared the decoder and finalized with zero
  tokens, so every client cancellation after the provider had reported usage
  was persisted as free traffic that upstream still billed. Client cancellation
  now folds midstream usage on the same guard as a stored natural terminal, and
  a new `coordinator_c008` test pins the cancelled-after-usage case.

- **A withdrawn model no longer wedges catalog persistence.** Durable
  withdrawal deleted the `models` row while `model_price_snapshots.model_id`
  references it with NO ACTION, so an account with any price snapshot failed
  its entire persist batch. The account could never apply a withdrawal again:
  the event was emitted, the durable state was not updated, and the next tick
  repeated the same failure. The withdrawal now deletes the dependent price
  snapshots in the same transaction.

- **A `Retry-After` hint can no longer bypass backoff escalation.** A
  `Retry-After: 0` satisfied the "honor the header" branch and produced a zero
  delay, leaving a limited account immediately re-admittable, and any hint below
  the policy base delay skipped the escalation rungs. A zero hint is now treated
  as absent and every honored hint is floored at the policy base delay.

- **A model-scoped backoff now escalates.** `ModelUnavailable` disables a model
  without touching the account counters, but it computed its delay from the
  account's `consecutive_failures`, which that path never advances: every
  occurrence got the same first rung and a persistently failing model was
  retried forever at a fixed delay. Model-scoped effects advance a dedicated
  per-model rung, seeded from the durable rung on hydration and cleared by a
  success for the same model.

- **The 5h quota fallback window is five hours wide.** With no persisted
  snapshot, the 5h horizon was answered from a one-hour rolling window, so the
  fallback under-counted usage against the 5h caps and scored a busy account as
  unloaded. The fallback window now covers the horizon it answers.

- **A refused claim release no longer strands the claim.** `release_active_claim`
  and `rollback_claim` released the estimator's pending reservation before
  decrementing the active count, so a failed decrement left a `Pending` claim
  holding no ownership: nothing was finalized, and a later release or rollback
  double-decremented. Active-count ownership is now checked before any estimator
  mutation, under the same lock.

- **A refused claim publication compensates its reservation.** `select_and_claim_for_account`
  added a pending quota claim and acquired the circuit-breaker probe before
  `publish`, and `publish` fails on a poisoned claim book. Nothing was released
  on that path, so a poisoned book grew `pending_requests` monotonically and made
  every later account look quota-exhausted. The pending claim and the probe are
  now compensated before the error returns.

- **A persistently unresolved model protocol stops rewriting the row.** The
  persist comparison compared a stored `NULL` against the literal `"unresolved"`,
  so a model that never resolved a protocol was rewritten as a permanent no-op
  update on every tick. The comparison now uses the same stored projection the
  write applies.

- **A quarantined model stays bounded across process restarts.** Inserting a
  new quarantine entry during hydration skipped the capacity prune that every
  other insert path runs, so a restart could leave the map above its cap.

- **An idle timeout is recorded as one outcome.** A single idle-timeout terminal
  incremented both `stream_idle_timeout` and `upstream_midstream_error`, so
  transport-failure rates double-counted stalls and the last diagnostic was
  overwritten with the second label.

- **A successful update and install are no longer reported as failures.** The
  post-update cleanup returned `ReplacementFailed` when the committed binary's
  rollback copy could not be unlinked, and a parent-directory fsync failure
  after an atomic rename failed the whole deploy — both after the content was
  already committed. Rollback cleanup is now best effort and a rejected
  directory fsync is a durability warning.

- **Config key matching no longer allocates per candidate.** The case-insensitive
  prefix scan lowercased the remaining key for every offset, so each comparison
  allocated a `String`; it now compares ASCII case-insensitively in place.

- **Test fixtures tear down on an observable signal.** The local provider and
  stream fixtures were driven by a script count and joined behind a discarded
  timeout, so a test that consumed fewer requests than it scripted paid the full
  join window and a hung task passed silently. The accept loops now run on an
  explicit shutdown signal (including the scripted stream stalls), and `join`
  asserts the task actually stopped. The `coordinator_c009` suite drops from
  62 s to under 2 s and `coordinator_c011` from 49 s to 4 s.

## [0.8.0] - 2026-09-11

### Changed

- Rust is the canonical runtime for supported releases;
  config paths, database state, API URLs, CLI names, and dashboard behavior
  remain compatible.
- The PyPI channel publishes native platform wheels for Linux x86_64, Linux
  aarch64, and macOS arm64. Windows remains unsupported and there is no source
  or universal-wheel fallback.
- Exact package-manager-owned upgrades and downgrades are supported, including
  the catalogued Python-era rollback window. Standalone Rust binaries update
  from verified GitHub raw assets instead.
- The native runtime has a lower process/runtime dependency footprint than the
  Python reference characterization; this is descriptive, not a benchmark
  claim.
- Historical Python packages remain immutable external artifacts. Migration
  history and exact-version rollback policy are documented in `docs/`.

## [0.8.1] - 2026-09-30

### Changed

- **Optional semantic model routing closure.** Configured virtual model aliases
  now resolve across Chat Completions, stateless Responses, and Anthropic
  Messages before concrete-model validation. Virtual aliases appear in
  `/v1/models`, sticky affinity remains process-local and header-local, and
  bounded routing diagnostics are available from `/api/stats/runtime`.

- **Model-info enrichment lifecycle correction.** Model-info startup now runs
  one bounded external pass, and the existing generation-leased
  `catalog_refresh` event now performs bounded due enrichment on every
  opportunity. Both runtime callback-construction paths share the same leased
  generation helper; source failures remain isolated from catalog discovery
  and routing. The legacy `model_info.refresh_interval_s` field is retained
  for compatibility but is deprecated and no longer represents a scheduler.
- **Plan 159 reasoning capability source precedence.** Removed static
  OpenCode Go reasoning seeds and model-family effort inference. Live
  provider metadata, verified provider-scoped model-info metadata, and
  operator overrides now merge by explicit fact with truthful provenance;
  missing reasoning controls remain unknown.
- **Plan 085 runtime closure.** The lean profile was compared with the
  planning-baseline SBC-shaped profile using the existing runtime snapshot and
  short manual process measurements. The comparison confirmed fewer worker
  threads, optional background work, DNS state, and outbound sockets on the
  final profile; workstation RSS was noisy and no Raspberry Pi claim is made.
  The manual performance harness now installs the canonical generation-owned
  finalization supervisor instead of relying on the removed direct fallback.
- **Plan 084 legacy-path and CI pruning.** Requests now require a published
  runtime generation and the canonical finalization supervisor. The provider
  bound request is the sole provider-payload authority; the unreleased
  database recovery compatibility surface and selection-claim state-machine
  module were removed. The Granian `pname` extra remains because the serve
  path uses process naming; the base package was tested and rejected. CI and
  development dependencies are split, and documentation-only workflow
  changes are filtered from CI.
- **Routing-failure isolation hardening.** A single request's failure path can
  no longer poison routing for unrelated models. `EffectsApplier.apply_once`
  marks each effect-step flag *before* invoking the side-effecting function
  and wraps every step in a bounded `except`, so an exception in one step
  cannot leave the applier in a half-applied state on retry and cannot
  prevent the remaining steps from running. `ModelCatalogCache.mark_model_unavailable`
  short-circuits when the (account, model) pair is not present, so a
  misclassified call cannot widen its blast radius. Tests:
  `tests/unit/test_routing_isolation.py` cover scoped model quarantine, the
  no-account-disable path for keyword false-positives in client-error bodies,
  5xx cooldown non-extension to siblings, and applier resilience under partial
  side-effect failure.
- **muse-spark-1.2-contributor routing fix.** Three coordinated changes
  restore the canonical ``OpenCode Go`` Muse Spark request path and stop
  one model's failure from black-holing sibling models on the same
  subscription:

  1. `ProviderBoundRequest.set_provider_payload` and
     `adopt_provider_payload` now clear the dispatch-freeze flag when a new
     generation begins. Pre-fix, the post-selection transcoder's
     `adopt_provider_payload` raised `RuntimeError: provider payload is
     frozen` after the first attempt's serialization, breaking every retry
     against a different selected provider.

  2. `RequestCoordinator._determine_thinking_rejection_status` now
     aggregates per-provider capability overrides when the collapsed
     entry reports `unknown`. Provider-scoped capability metadata (for
     example, the canonical OpenCode Go capability for
     `muse-spark-1.2-contributor`) lives in the provider-scoped cache row,
     so the previous bare-model lookup missed it and surfaced a misleading
     client-validation 400. The
     capability-error path now requires `rejected_status` to be truly
     `unknown`/`unsupported` before surfacing the 400; otherwise the
     router falls through to a transient `No accounts available` (503).

  3. `EffectsApplier._apply_account_effect` now skips
     `HealthManager.record_failure` when the classifier set
     `model_effect="quarantine"` — the per-model disable is the only
     shared-state penalty in that case. Pre-fix, a single muse-spark 5xx
     per account advanced the account-wide circuit breaker so five
     per-model 5xxes tripped the breaker for ALL models on the same
     subscription. Post-fix, sibling models on the same opencode-go
     account keep routing while only muse-spark-1.2-contributor is
     quarantined for the bounded TTL. Tests:
  `tests/integration/test_muse_spark_live_e2e.py` (3 tests covering the
  end-to-end live routing path with thinking controls and sibling-model
  isolation), `tests/integration/test_muse_spark_capability_status_attribution.py`
  (catalog + status attribution), and `tests/unit/test_provider_bound_request.py`
  + `tests/unit/test_effects_idempotency.py` (per-fix unit coverage).

### Added

- **PendingGenerationSwap staged-swap protocol for atomic reload publication.** `PendingGenerationSwap` (`src/eggpool/runtime_manager.py`) splits the coarse `install_candidate()` into explicit `stage()` → `commit()`/`rollback()` → `finalize_retirement()` boundaries. The staged swap gates lease admission so no request can acquire the candidate generation until the SQLite commit and required process transitions succeed. On rollback, the old generation is restored and lease admission reopens atomically. Diagnostics expose `staged`, `candidate_generation_id`, `old_generation_id`, and `stage_started_at`. Tests: `tests/unit/test_control_server.py`, `tests/unit/test_reload_security.py`.
- **Event-driven lease gate replacing polling in `RuntimeManager.acquire()`.** During a staged swap, `RuntimeManager._lease_gate_event` blocks new `acquire()` callers on an `asyncio.Event` rather than polling. The gate is released (event set) on commit or rollback. Shutdown wakes blocked acquisitions and returns the controlled 503 path.
- **Process transitions now execute inside the SQLite transaction.** The commit path in `ReloadManager` applies provider/account SQL, process transitions, and runtime publication all within a single `db.transaction()`. If any step fails, the entire transaction rolls back atomically — no partial state is visible. On commit failure, `TransitionApplyResult.rollback_applied()` undoes process transitions in reverse order before the DB layer rolls back.
- **`TransitionApplyResult` for proper rollback/finalization lifecycle.** `TransitionApplyResult` (`src/eggpool/reload_transaction.py`) tracks applied transitions, supports `apply_all()`, `rollback_applied()` (reverse-order rollback with error aggregation), and `finalize_all()` (post-commit cleanup). `preflight_all_transitions()` runs preflight on every transition in declared order without mutating state.
- **`EffectiveStateTransition` sentinel-based rollback.** `EffectiveStateTransition` uses a `_MISSING` sentinel to distinguish three rollback cases per attribute: attribute absent before preflight → delete it; attribute present with `None` → set to `None`; attribute present with a real value → restore it. Correctly handles `app.state` compatibility mirrors.
- **Expanded `TransactionState` enum with staged-swap states.** `TransactionState` adds `PROCESS_TRANSITIONS_PREFLIGHTED`, `RUNTIME_STAGED`, `RUNTIME_SWAP_COMMITTED`, and `OWNERSHIP_TRANSFERRED` to distinguish staged, committed, and externally visible publication boundaries. The state machine now tracks the full lifecycle of the staged-swap protocol.
- **Control socket hardening: SO_PEERCRED buffer validation, fail-closed stale socket classification, inode replacement protection, runtime directory permission verification.** `_reject_unmatched_peer_uid()` validates the complete `struct ucred` buffer and rejects mismatched UIDs on Linux; `_clean_stale_socket()` uses inode identity checks (device+inode captured before and after probe) to prevent pathname replacement races; `_restrict_socket_permissions()` verifies 0o600 mode after setting; `_verify_runtime_dir()` enforces 0o700 mode and correct UID ownership. Tests: `tests/unit/test_control_server.py`, `tests/unit/test_reload_security.py`.
- **Live configuration rehash** (`eggpool rehash`): control socket, reload
  manager, atomic generation swap, and non-disruptive old-generation retirement.
  All configuration fields remain `RESTART_REQUIRED` for now; the
  infrastructure is ready for future `LIVE` field classification.
- **Live configuration rehash closure pass (Phases 1-5).** The first
  deliberately bounded set of configuration paths is now `LIVE` so
  `eggpool rehash` actually applies supported changes to a running process.
  The `[providers]`, `[accounts]`, `[model_overrides]`, `[model_capabilities]`,
  and all `[routing]` fields support live rehash; the closure-pass diff
  algorithm inherits the parent collection's `LIVE` disposition for expanded
  per-key paths (`providers.<id>`, `accounts.<provider>/<name>`,
  `model_overrides.<id>`, `model_capabilities.<id>`) so adding a new provider
  through `rehash` publishes a generation rather than rejecting with
  `restart_required`. Every other field stays `RESTART_REQUIRED` until a
  live replacement path is added in a separate diff; the unit test
  `test_live_field_inventory_matches_expected` pins the actual set of `LIVE`
  paths and fails closed on accidental expansion. Initial startup and
  candidate generation construction now share a single
  `register_runtime_tasks()` helper (`src/eggpool/runtime_tasks.py`) so the
  process-level E2E test
  (`tests/integration/test_rehash_streaming_swap.py`) can prove streaming
  generation swap end-to-end with a real `eggpool serve` subprocess, a
  mock upstream, and `eggpool --config X rehash` against the control socket.
  Stable exit codes (`src/eggpool/cli_exit_codes.py`) make the `rehash`
  command scriptable (0=ok, 1=validation, 2=restart-required,
  3=control-unavailable, 4=busy, 5=prep-failed, 6=digest-mismatch); `--json`
  output is supported. `eggpool accounts connect` and `eggpool accounts
  logout` route through the same helper via
  `providers.connect.apply_or_restart` so they apply `LIVE` changes when
  the server is running and fall back to `restart_server()` only when the
  control socket is unreachable. Documentation in
  `docs/live-config-rehash.md`, `docs/deployment.md`, `architecture/README.md`,
  `AGENTS.md`, and `.opencode/skills/architecture/SKILL.md` updated. See
  `plans/2026-07-13-live-config-rehash-closure-plan.md`.
- **Live config rehash polish pass (workstreams 1-5).** Observational
  E2E tests now prove config digest + credential fingerprint changes;
  provider removal is end-to-end tested; deterministic concurrency test
  seam (`preparation_event` hook on `ReloadManager`); safe `connect`/`logout`
  fallback via `resolve_apply_outcome()` that never silently restarts a
  healthy server; standardized 9-key `--json` contract
  (`cli_rehash_format.py`); busy stage (`reload_in_progress`) now exits 4;
  secret-safe diagnostics. The LIVE field inventory is unchanged.
- **Live config rehash closure pass D1 (request-policy expansion).**
  The request-path policy fields the candidate builder already constructs
  as generation-owned objects are now classified `LIVE` so `eggpool rehash`
  publishes the new policy without restarting. Concretely: the entire
  `[transcoder]` block, the entire `[compression]` block (including
  `[compression.synthetic_cache_controls]`), and the entire `[cache]`
  block (including `[cache.synthetic_cache_controls]`) are `LIVE`;
  the runtime-tunable subset of `[models]` (`expose_mode`,
  `collapse_models`, `refresh_interval_s`, `stale_after_s`,
  `allow_stale_catalog`) is `LIVE`; and
  `security.persist_redacted_error_detail` is `LIVE`. The
  `_disposition_for()` helper inherits `LIVE` from `transcoder`,
  `compression`, `cache`, and `models` for the expanded per-key paths
  so adding a new field through `rehash` publishes a generation
  rather than rejecting with `restart_required`. Startup-only fields
  in `[models]` (`startup_refresh`, `ping_retain_days`,
  `catalog_withdrawal_policy`), the entire `[upstream]` block, and the
  entire `[model_info]` block stay `RESTART_REQUIRED`. The new
  inventory is pinned by `test_live_field_inventory_matches_expected`
  and the new `test_request_policy_sub_paths_inherit_live` test in
  `tests/unit/test_config_reload_policy.py`. Identity separation
  between active and candidate policies is pinned by
  `TestMilestoneD1CandidateBuild` in `tests/unit/test_reload_manager.py`,
  and end-to-end behavioral reload for each new family is pinned by
  the seven `test_d1_*` tests in
  `tests/integration/test_rehash_streaming_swap.py` (transcoder loss
  policy, compression enabled/disabled, cache synthetic controls,
  models collapse/expose, prefer-native toggle, persist-redacted-
  error-detail, and old-stream/new-request split semantics). A new
  repeated-reload soak test (`TestMilestoneD1RepeatedReloadSoak`)
  exercises 25 alternating loss-policy reloads and asserts no
  retiring-slot leaks and per-generation identity separation.
Documentation in `architecture/README.md`, `docs/live-config-rehash.md`,
   and `AGENTS.md` updated. See
   `plans/2026-07-14-live-config-rehash-final-milestone-d1-request-policy-expansion.md`.
- **Dispatch stability milestone A** (`plans/2026-07-15-dispatch-stability-milestone-a-scheduler-and-baseline.md`).
  Four coordinated fixes: (A1) `SupervisedTask._run_periodic_loop()` now
  resolves the initial delay ONCE before the loop and switches to
  `interval_s` after the first tick — previously `initial_delay_s` was
  re-applied on every iteration, so tasks with a short `initial_delay_s`
  and longer `interval_s` ticked at the initial-delay cadence forever.
  (A3) `SupervisedTask.snapshot()` exposes new cadence diagnostics —
  `configured_interval_s`, `configured_initial_delay_s`,
  `initial_delay_consumed` (true after the one-time initial delay is
  waited out), `previous_tick_started_at`, `observed_last_interval_s`
  (time between the last two tick starts), `last_tick_drift_s` (actual
  tick start minus scheduled tick start), and `tick_in_progress` —
  surfaced under `/api/stats/runtime`. (A4) New `LocalPreUpstreamRecorder`
  in `src/eggpool/runtime_dispatch.py` measures the full EggPool-side
  window from ASGI handler entry (`request_received_monotonic_ns`,
  captured at the top of `handle_proxy_request`) to just before
  `httpx.AsyncClient.send()`; distinct from the existing
  `DispatchOverheadRecorder`, which covers only the coordinator-internal
  slice from `ProxyRequestContext.started_monotonic_ns`. Exposed via
  `runtime_metrics.local_pre_upstream`. (A5) A deterministic manual dispatch
  diagnostic exercises serial and
  concurrent native dispatches, cancellation under load, database
  contention snapshot shape, background-task cadence drift, and runtime
  metrics surface — pinned under the `performance` marker so it can be
  re-run without slowing the ordinary suite. (A6) New
  `_log_operational_profile()` in `src/eggpool/app.py` emits a single
  structured startup log (`Operational profile: ...`) with workers,
  runtime_threads, database_worker_threads, stats_db_separate,
  WAL/synchronous/busy_timeout, routing_trace_mode/sample_rate,
  metrics_write_mode/flush_interval_s, transcoder/compression/cache
  enabled flags, and background task counts split by ownership
  (`task_total`, `task_process_owned`, `task_generation_leased`). The
  scheduler is fixed-delay: the next interval begins after the previous
  tick completes, preventing overlapping ticks. A failing first tick
  does not reset the initial-delay state; only `stop()`/`start()`
  reapplies it. Cadence semantics and inventory are pinned by
  `tests/unit/test_periodic_cadence.py` (13 tests),
  `tests/unit/test_dispatch_timing_boundaries.py` (6 tests),
  `tests/unit/test_operational_profile.py` (3 tests), and the existing
  `tests/unit/test_runtime_task_inventory.py` (35 tests). Documentation
  in `architecture/README.md`, `AGENTS.md`, `.opencode/skills/architecture/SKILL.md`,
  `.opencode/skills/development/SKILL.md`, `docs/deployment.md`,
  `docs/raspberry-pi.md`, and `README.md` updated.
- **Dispatch stability milestone B (selection-claim lock deconvoying).**
  `RequestCoordinator._select_and_persist_attempt` now splits selection
  into three phases around a new `RequestCoordinator._selection_claim_lock`:
  Phase A claims an account and resolves identity under the lock, Phase B
  persists the durable rows (`_persist_dispatch_bundle`) OUTSIDE the lock
  so a SQLite waiter can no longer convoy other selectors, and Phase C
  re-acquires the lock for runtime publication
  (`_publish_runtime_state`). Compensation on Phase C failure goes
  through `_compensate_or_rollback_claim`, which decrements the active
  count, finalizes the attempt as `PostCommitInterrupted`, releases the
  circuit-breaker health slot, and tags the context with
  `post_commit_interrupted`. The plan's acceptance criterion #1 (no DB op
  under the lock) is pinned by
  `tests/unit/test_coordinator_claim_lock_scope.py::test_db_io_runs_outside_selection_claim_lock`,
  which instruments `Database.transaction()` and asserts the transaction
  window never overlaps the lock-held window. The plan's acceptance
  criterion #6 (release exactly once) is pinned by
  `tests/unit/test_selection_claim.py::test_release_health_slot_only_once`,
  `test_release_health_slot_with_no_holder_is_no_op`, and
  `test_release_health_slot_with_none_health_manager_is_safe`. A new
  frozen `SelectionClaim` dataclass and `SelectionClaimTracker` state
  machine (`PLAN -> CLAIM -> PERSIST -> COMMITTED -> PUBLISHED`, with
  `ROLLED_BACK` as a terminal divert) live in
  `src/eggpool/request/selection_claim.py`; process-local counters live on
  `SelectionClaimDiagnostics` and surface under `/api/stats/runtime`
  `selection_claims` (`claims_created`, `claims_committed`,
  `claims_published`, `claims_rolled_back_before_persistence`,
  `ambiguous_commit_reconciliations`,
  `post_commit_publication_failures`,
  `compensation_successes` / `compensation_failures`,
  `max_concurrent_claims`, and `claim_lock_wait_overflows` /
  `claim_lock_wait_recent`). Nine new span keys are registered
  (`SPAN_SELECTION_CLAIM_WAIT`, `SPAN_SELECTION_CLAIM_HELD`,
  `SPAN_SELECTION_REVALIDATION`, `SPAN_DISPATCH_PERSISTENCE_WAIT`,
  `SPAN_DISPATCH_PERSISTENCE_TRANSACTION`,
  `SPAN_DISPATCH_PERSISTENCE_COMMIT`, `SPAN_POST_COMMIT_PUBLICATION`,
  `SPAN_CLAIM_ROLLBACK`, `SPAN_POST_COMMIT_COMPENSATION`). The legacy
  `_select_lock` is retained as a back-stop and is unused by the
  post-milestone-B hot path. Test coverage spans
  `tests/unit/test_selection_claim.py` (16 unit tests),
  `tests/unit/test_selection_claim_diagnostics.py` (10 unit tests), and
  `tests/unit/test_coordinator_claim_lock_scope.py` (4 integration
  tests). Documentation in `architecture/README.md` § Lock scope and
  publish ordering and `AGENTS.md` updated.

### Dispatch Stability Milestone G — Soak Validation, Rollout, and Operational Closure

- Added `ConsistencyAuditor` (`src/eggpool/db/consistency_audit.py`) for read-only database lifecycle invariant checks
- Added soak test suite (`tests/soak/`) with eight canonical workload profiles
- Added early/late window stability ratio gates (dispatch p95 ≤ 1.20x, p99 ≤ 1.50x)
- Added resource plateau validation (RSS, thread count, reservation cleanup)
- Added configuration profiles documentation (`docs/config-profiles.md`)
- Added operator runbook for dispatch stability diagnostics (`docs/operations/dispatch-stability.md`)
- **Runtime-thread policy correction.** `server.threads` defaults to `1`
  (single event-loop thread is canonical). Values > 1 emit a startup
  warning; the supported default is `threads=1`. Documentation across
  `architecture/README.md`, `AGENTS.md`, and operator runbooks updated to
  reflect the corrected default. The `threads=4` guidance was
  retired — `asyncio.Lock` primitives are loop-bound and multi-loop
  access is unsupported without operator verification.
- **Slow-writer burst fairness tests** (`tests/unit/test_slow_writer_burst_fairness.py`).
  Validates that dispatch latency remains bounded when concurrent slow
  upstream writers share the dispatch pipeline. Part of the dispatch
  stability closure pass.
- **Extended soak runner** (`scripts/run_dispatch_stability_soak.py`).
  Canonical long-running dispatch stability validation with `smoke`,
  `extended`, and `ci` modes, configurable workload profiles, and
  artifact output (stability gates, resource plateau, DB consistency).
- **Extended stability gates** (`tests/soak/test_extended_stability_gates.py`).
  Long-duration validation of dispatch latency stability, resource
  plateau, and database consistency under sustained load. Gated behind
  the `extended_soak` pytest marker.
- **Dispatch stability closure pass.** Documentation and operational
  claims corrected across `AGENTS.md`, `architecture/README.md`,
  `docs/operations/dispatch-stability.md`, and `CHANGELOG.md`. Test
  command inventory updated with slow-writer, extended soak, and soak
  runner commands.

### Fixed

- **Provider-suffixed model ids no longer leak the ``/provider-id``
  suffix to upstream.** ``/v1/models`` exposes provider-scoped entries in
  the form ``<model-id>/<provider-id>``. When a client used one of those
  suffixed ids against an endpoint whose body is transcoded or rewritten
  -- ``/v1/chat/completions`` for an Anthropic model, or any cross-
  protocol retry -- the suffix leaked into the JSON body the upstream
  received, which rejected the request with ``Model <model-id>/<provider-id>
  is not supported``. The proxy layer now normalizes the in-memory
  payload's ``model`` field to the parsed base id at every point where a
  body is rebuilt for upstream dispatch: the transcode preflight cache
  (`handle_proxy_request` in `src/eggpool/api/proxy_request.py`), the
  coordinator's re-translation reset
  (`_apply_selected_provider_transcode` in
  `src/eggpool/request/coordinator.py`), and the legacy provider-request
  adapter (`RequestCoordinator._legacy_provider_request`). The
  immutable ``client_payload`` contract is preserved -- only the
  provider-bound snapshot loses the suffix. Regression coverage is
  parameterized across multiple model ids in
  `tests/unit/test_prepared_transcode.py` (`TestCoordinatorResetStripsProviderSuffix`)
  so the fix is model-agnostic and future model names are covered by
  default.

## [0.6.0] - 2026-07-09

### Fixed

- **Python hot-path corrective polish.** Closure pass over the Phase 1-5 landing: selection lock wait/held spans (`selection_lock_wait`, `selection_locked`) now record exactly one sample per attempt via explicit `record_ns()` calls after the lock exits — the placeholder `_maybe_span` blocks inside `_select_and_persist_attempt()` were double-sampling these metrics, depressing p50/p95 and masking real concurrency contention. `CompressionResult` now carries applier-derived `candidate_count`, `eligible_candidate_count`, `suppressed_candidate_count`, and `applied_transform_count` so safe-mode observation counts meaningful candidates without a second observe pass. Safe-mode `apply_safe_compression()` remains a single pass: no-op returns the original payload by identity, applied runs return a path-level copy-on-write payload. `_copy_with_replacements()` receives direct unit coverage for no-op identity, single dict/list paths, multiple shared-prefix and disjoint-branch replacements, duplicate-path last-wins, invalid-path fail-closed, chained transforms, and strict structural-sharing identity of untouched branches. `/api/stats/runtime` `dispatch_spans` is rendered on the runtime dashboard as a `Dispatch spans` panel showing actionable spans (`coordinator_pre_upstream`, `segmentation`, `compression_analyze`, `compression_apply`, `selection_lock_wait`, `selection_locked`, `routing_trace_write`) with p50/p95/max plus `sample_count`; absent spans render as "not observed in recent window" instead of `0 ms`. Behavioral regression guards land in `tests/unit/test_hotpath_corrective_polish.py` and `tests/unit/test_runtime_dispatch_spans_dashboard.py` so an accidental reintroduction of duplicate safe-mode analyze, unconditional deep-copy, double lock-span sampling, or zero-filled dashboard spans is caught at unit-test time. Documentation in `architecture/README.md`, `AGENTS.md`, `.opencode/skills/architecture/SKILL.md`, and `README.md` updated to reflect the corrected copy-on-write semantics. Migration 0043 checksum refreshed for the stale-comment edit.

### Changed

- **Low-power dashboard performance optimization (Raspberry Pi / SBC).** Default install now targets dashboard responsiveness on Raspberry Pi 4/5 and similar SBC hardware while keeping the single Granian worker process model. `DatabaseConfig.worker_threads` defaults to `2` so `app.py:_lifespan_runtime` opens a separate read-only `stats_db` connection on file-backed SQLite — dashboard analytics no longer queue behind request-path writes on the shared connection lock. `ServerConfig.threads` defaults to `2` so the single worker can multiplex streaming proxy traffic + dashboard requests without single-event-loop starvation. Granian `workers=1` is unchanged. `RoutingTraceConfig.mode` defaults to `"sampled"` with `sample_rate = 0.05` and `include_score_components = False`, reducing routing-decision insert volume by ~20x on default installs. The CLI startup log line `Granian profile: workers=1 runtime_threads=N database_worker_threads=M access_log=...` makes the effective profile visible at every `eggpool serve` start.
- Dashboard HTML and JSON handlers (`handle_runtime`, `handle_cache`, request-shaping/compression/transcoding JSON routes) now use the lifespan-wired `app.state.stats` and pass `use_cache=True` for the heavy aggregate methods (`get_transcoding_stats`, `get_cache_observability`, `get_canonical_request_segmentation`, `get_compression_observability`, `get_compression_runtime`, `get_compression_policy_stats`, `get_cache_stability`, `get_synthetic_cache_summary`, `get_compression_tuning_window_metrics`). The 30s in-memory dashboard cache keeps repeated renders off the database; API endpoints that are documented as exact remain exact. `DashboardTelemetry` (`src/eggpool/dashboard/telemetry.py`) records per-route render durations in a 100-sample rolling buffer; `RuntimeMetricsService._snapshot_dashboard_telemetry` exposes `{recent_render_ms_p50, recent_render_ms_p95, slowest_recent_route, separate_stats_db, runtime_threads, database_worker_threads, routing_trace_mode}` under `/api/stats/runtime`.
- Background tasks register with explicit `initial_delay_s` offsets (`metrics_flush=5s`, `usage_window_refresh=15s`, `stale_request_finalizer=25s`, `health_disabled_models_prune=40s`, `model_info_canonical_backfill=10s`) so 30s/60s-cadence ticks do not cluster on the same wall-clock second. `background/periodic_initial_offset(name, interval_s, *, max_fraction=0.5)` is the deterministic-from-name helper for future additions. Startup crash recovery is unchanged.
- `docs/deployment.md` adds a Performance Profiles section (balanced / minimum-footprint / full-diagnostics) with a symptom-to-knob troubleshooting table. `docs/raspberry-pi.md` documents the recommended profile for Pi-class installs.

## [0.5.3] - 2026-07-05

### Fixed

- Installer Python selection now applies the documented 3.11-3.14 support
  window to both version-suffixed probes and the bare `python3` fallback, so
  Python 3.15+ is rejected until the Granian/PyO3 dependency stack supports it.

## [0.5.0] - 2026-07-01

### Changed

- **Mobile dashboard topbar lays burger, brand, and refresh on one row.** Hoisted the burger button out of `<nav class="topnav">` and rendered it as a sibling before the `<h1>` so the mobile flex layout puts [burger][EggPool][↻] inline instead of stacking the brand title on its own row beneath the icons. The `<nav>` keeps `margin-left: auto` on wide viewports (so the menu and refresh stay right-aligned) but drops to inline `width: auto` on mobile so the three icons stay grouped on one row. The brand title shrinks to `flex: 0 0 auto` (was `flex: 1 1 100%` with centered text) to match its intrinsic content width.
- **Burger button no longer carries a tooltip.** The hamburger glyph is self-explanatory on a phone, so `data-tooltip="Open page menu"` and the companion `data-tooltip-open-label="Close page menu"` swap attributes were retired. The `aria-label` still swaps between the open and close copy so assistive tech announces the state. The expanded-state tooltip suppression CSS rule and the JS swap path were dropped with it.

## [0.4.8] - 2026-07-01

### Changed

- Refined model-info status from enriched detail and normalized provider-suffixed lookups.
- Centralized Anthropic usage token mapping into usage module.
- Added model capabilities normalizer and routing eligibility enhancements.
- Fixed burger icon transform-box to fill-box for correct rotation pivots.

## [0.4.7] - 2026-07-01

### Changed

- **Pruned stale skills, plans, and documentation.** Removed duplicate `.agents/skills/` directory (identical to `.opencode/skills/`). Removed 35 orphaned completed plans from `plans/` (retained 10 plans still referenced from architecture docs). Updated `AGENTS.md` file organization with `_share` directory. Updated `architecture/README.md` package structure to include missing modules (`config.py`, `config_utils.py`, `deploy_user.py`, `onboard.py`, `toml_edit.py`).

## [0.4.6] - 2026-06-30

### Fixed

- **SQLite integer overflow protection for accounting values.** Added `clamp_sqlite_integer()` to prevent overflow when persisting microdollar costs, token counts, and quota reservations to SQLite's 64-bit INTEGER columns. Applied across pricing, cost reporting, quota estimation, and cost calculation paths so extreme upstream metadata or attacker-crafted payloads cannot produce unpersistable values.

## [0.4.5] - 2026-06-30

### Fixed

- **Transcoder preserves `stream` flag in OpenAI-to-Anthropic request encoding.** The `stream` field is now carried through from the incoming OpenAI request to the upstream Anthropic request instead of being dropped, ensuring streaming requests are forwarded correctly.

## [0.4.4] - 2026-06-30

### Fixed

- **Provider-scoped transcodable protocol lookup**. `get_transcodable_protocols` and `count_eligible_accounts_for_protocol` on `ModelCatalogCache` now accept an optional `provider_id` filter so protocol inference and eligibility counting only consider accounts that belong to a specific provider. `_infer_upstream_protocol` in `proxy_request.py` and `RequestCoordinator._resolve_upstream_protocol` pass the selected account's `provider_id`, preventing cross-provider protocol leakage when the same model is served by providers with different protocol surfaces.
- **MiniMax token-plan contract warning**. `check-config` now emits a warning when a MiniMax provider entry targets `api.minimax.io` with `openai` protocol but does not use the `/anthropic` path — token-plan keys hitting the OpenAI `/v1/chat/completions` surface can return upstream `insufficient balance (1008)` errors.
- **`build_upstream_headers` now receives the upstream protocol**. The coordinator passes `context.upstream_protocol` to `build_upstream_headers` so protocol-specific auth header construction (e.g. `x-api-key` for Anthropic vs `Authorization: Bearer` for OpenAI) uses the correct upstream protocol instead of the client's protocol.

## [0.4.3] - 2026-06-30

### Added

- **Phase 6.1: Tool-Use Transcoding**. Bidirectional OpenAI ↔ Anthropic tool calling translation for both streaming and non-streaming requests. The transcoder now lifts `tools`, `tool_choice`, assistant `tool_calls` history, `role: "tool"` history, and `tool_use` / `tool_result` content blocks across protocols instead of dropping them with a warning.
  - **Body translation**: `OpenAIToAnthropic.encode_request` / `decode_response` and `AnthropicToOpenAI.encode_request` / `decode_response` translate `tools[]`, `tool_choice` (string ↔ object shapes), `parallel_tool_calls` (`true` omitted; `false` dropped with `parallel_tool_calls_collapsed` warning since Anthropic has no parallel-disable knob), assistant `tool_calls[]` ↔ `content[].tool_use`, and `role: "tool"` ↔ `content[].tool_result` blocks. `tools[].function.strict` is dropped (no Anthropic equivalent); `tools[].cache_control` is dropped on the Anthropic → OpenAI path.
  - **Streaming tool_call delta translation**: `OpenAIToAnthropicStreaming` and `AnthropicToOpenAIStreaming` extend their state machines to track `content_block_start` / `input_json_delta` / `content_block_stop` triples and emit OpenAI `tool_calls` deltas in insertion order; the reverse direction buffers `tool_calls[*].function.arguments` chunks keyed on `tool_calls[*].index` and flushes Anthropic `tool_use` blocks on `finish_reason: "tool_calls"`. `flush()` emits a final delta for any slot whose `content_block_stop` never arrived so the client never hangs on a missing terminal.
  - **Tool-call ID translation map**: a per-request `ToolCallIdMap` (on `TranscodeContext.id_map`) mints `call_<24 hex>` and `toolu_<24 hex>` ids so the two namespaces never collide. Both `generate_openai_id()` and `generate_anthropic_id()` produce 24 hex characters after the prefix. The map is per-`TranscodeContext`, so concurrent requests cannot collide.
  - **`pause_turn` sentinel handling**: Anthropic's `pause_turn` `stop_reason` maps to `finish_reason: "tool_calls"` plus a synthetic tool_call entry `{"id": "call_pause_turn_<request_id>", "type": "function", "function": {"name": "__eggpool_pause_turn__", "arguments": "{}"}}`. OpenAI clients detect the sentinel by name and resume the turn with the same `tool_use_id`. A `pause_turn` loss warning is appended whenever the sentinel is synthesized.
  - **`stream_options.include_usage` lifting**: `OpenAIToAnthropic.encode_request` lifts `stream_options.include_usage` onto `TranscodeContext.request_include_usage` before the streaming transcoder runs. The streaming transcoder reads the flag to decide whether to forward upstream usage chunks to the OpenAI client. The wrapper object itself is dropped with a `dropped_field` warning.
  - **New loss-warning kinds**: `tool_call_id_translated`, `tool_call_id_changed`, `parallel_tool_calls_collapsed`, `malformed_tool_arguments`, `invalid_tool_choice`, `unsupported_tool_type`, `empty_tool_use_block`, `tool_result_image_dropped`, `tool_result_error_passthrough`, `cache_control_dropped`, `pause_turn`, `non_text_content_dropped`, `tool_result_inferred`. All are registered in `eggpool.transcoder.LOSS_WARNING_KINDS`. See `docs/transcoding.md` § Tool-Use Transcoding for the full catalogue.
- **Catalog non-destructive refresh contract.** `ModelCatalogCache.update_from_account()` now accepts `authoritative: bool = False, allow_withdrawals: bool = False`; both flags default to `False` so a failed, empty, or partial refresh cannot silently de-pool a healthy account. Operators opt into the old "refresh is the source of truth" behavior with `ModelsConfig.catalog_withdrawal_policy` (`preserve_until_health` default, `confirmed_once`, `confirmed_twice`). Under the default policy, health is the only de-pooling mechanism. `CatalogService._fetch_and_process_account()` returns an `AccountCatalogOutcome` enum (`SUCCESS_AUTHORITATIVE`, `SUCCESS_PARTIAL`, `SUCCESS_EMPTY`, `FAILED`, `SKIPPED`) plus an `AccountCatalogUpdateResult` summary row so the cache layer can stay non-destructive while operators still get full audit trail. `_log_refresh_summary` emits a single INFO line enumerating per-outcome counts after every cycle so catalog uncertainty shows up without enabling debug logging.
- **`eggpool accounts explain --gates`** (`src/eggpool/cli_full.py`) renders the per-account gate breakdown (config, credentials, health, circuit, provider id registry/catalog match, provider-supports-protocol, model support row/availability/freshness, provider-metadata-exists, protocol_match, local_quota_gate, final_eligible) as a compact text table. Backed by `Router.explain_account_eligibility(include_gates=True)` and `Router._collect_gate_status(...)`; the breakdown is informational — the canonical decision still comes from `_classify_eligibility`.
- **Same-tier account fairness rotor**: deterministic round-robin rotation for effectively tied same-tier accounts prevents routing starvation. Configurable via `[routing] fairness_mode`, `fairness_epsilon`, and `fairness_scope`. Defaults to `round_robin` with `provider_model_protocol` scope. Fairness decisions are recorded in `routing_decisions.score_components_json` under the `fairness` key for operator diagnostics. The `fairness` payload now includes the `scope` field, and each `top_candidates` entry carries `rank_before_fairness`, `rank_after_fairness`, and `fairness_band_member` for full traceability. The `FairnessRotor` position map is capped at 4096 entries (`_ROTOR_HARD_CAP`); when reached the entire map is cleared and rotation restarts from 0.
- **Bidirectional OpenAI ↔ Anthropic protocol transcoding.** When `[transcoder] enabled = true`, requests from clients using one protocol can be forwarded to upstream accounts that speak only the other. Initial scope is text-only requests and responses, plus streaming SSE. Tool calls, vision, and extended thinking land in a follow-up release. See `docs/transcoding.md` for the full translation table.
- New `eggpool stats transcoding [--period 1d|7d|30d]` subcommand for transcoding observability.
- New "Transcoding" card on the `/runtime` dashboard page.
- Structured INFO log per transcoded request with `request_id`, protocol direction, account, and loss-warning count.
- Boot-time INFO line when `[transcoder] enabled = true` so operators see the configuration at startup.
- **`routing_decisions.score_components_json` column (migration `0035`)** carries the per-account score breakdown captured by `QuotaFairScorer` at the moment the coordinator chose the selected account. The dashboard can now answer "why account A over account B?" without rescoring from quota tables. Includes `quota_score`, `inflight_penalty`, `health_penalty`, `final_score`, `weight`, `active_request_count`, `reserved_microdollars`, per-window `cost_*` and `capacity_*` microdollar values, `tier`, `requires_transcode`, and the top 5 near-tie candidates.
- **`eggpool accounts explain --model <id> [--provider P] [--protocol P] [--scores]`** subcommand (`src/eggpool/cli_full.py`) renders a Rich table listing every registered account with its live eligibility verdict and a stable `reason_code` (`disabled`, `auth_failed`, `quota_exhausted`, `cooldown`, `rate_limited`, `circuit_open`, `wrong_provider`, `no_protocol`, `protocol_mismatch`, `no_model`, `model_stale`, `ok`). With `--scores`, eligible accounts are also scored and the output includes priority, weight, active request count, reserved microdollars, and routing score. Re-evaluated on every invocation against the live registry + catalog so operators can diagnose routing skew without restarting the service.
- **`GET /api/stats/routing/eligibility`** JSON counterpart (auth-gated via the existing stats-route dependency list, `src/eggpool/api/stats.py`) returns the same per-account verdict list as a JSON document for programmatic dashboards and alerting.

### Changed

- `RequestCoordinator` now carries `upstream_protocol` alongside `protocol` on `ProxyRequestContext`. Behaviour is identical when `[transcoder] enabled = false`.
- **`ModelCatalogCache.update_from_account()` semantic shift — now non-destructive by default.** Both `authoritative` and `allow_withdrawals` keyword arguments default to `False`, so a per-account catalog update that omits previously-known support rows no longer silently de-pools those rows. Updates that already pass `authoritative=True, allow_withdrawals=True` continue to behave as before (and are still the only way to remove support via a refresh). All in-tree callers that intentionally destroy support — the destructive `prune_unused()` cleanup step and the explicit `update_from_account(...)` calls in `tests/unit/test_catalog.py` / `tests/integration/test_catalog_unresolved_models.py` — now pass both flags explicitly so the test suite continues to assert legacy destructive behavior. See `architecture/README.md` § Catalog Refresh Semantics.
- **`RequestCoordinator._select_and_persist_attempt()` lock scope.** The runtime publication step (`Router.increment_active_request_count` + `QuotaEstimator.add_reservation`) now runs INSIDE `_select_lock` AFTER the durable transaction commits but BEFORE the lock releases. The two contexts are written as explicit nested `async with` blocks (outer `_select_lock`, inner `_db.transaction()`). Note: collapsing them back into the previous compound `async with self._select_lock, self._db.transaction():` form would NOT by itself re-introduce the stale-score race on context-exit-order grounds — Python exits context managers right-to-left, so the transaction would still commit before the lock released. The actual bug was that the runtime publication block lived INSIDE the transaction body, so active-count and reserved-cost state were published before the durable transaction committed. The explicit nested form makes it hard to accidentally place publication inside the transaction while still keeping publication under `_select_lock`. The key invariant is block placement (publication must be outside the DB transaction body but still inside `_select_lock`), not context-exit order. The compensation chain (decrement → finalize-as-cancelled → release health slot → set `client_metadata["post_commit_interrupted"]` → re-raise) is preserved and still catches `BaseException` (including `CancelledError` / `SystemExit` / `KeyboardInterrupt`, all re-raised without being swallowed).
- `RoutingScore` gains diagnostic fields (`reserved_microdollars`, `cost_5h_microdollars`, `cost_7d_microdollars`, `cost_30d_microdollars`, `capacity_5h_microdollars`, `capacity_7d_microdollars`, `capacity_30d_microdollars`, `active_request_count`) so the scorer can return enough state to populate `score_components_json` without a second pass over the quota tables.
- `RoutingDecisionTrace` gains `score_components: Mapping[str, Any] | None` plus `to_score_components_json()`; `RoutingDecisionRepository.create()` accepts an optional `score_components_json` argument (defaults to `'{}'` for backward compatibility with rows inserted by code paths that have not yet been migrated).
- **`score_components_json` payload adds per-window utilization ratios and a tie-break summary.** The diagnostic JSON now carries `util_5h`, `util_7d`, `util_30d` (None when capacity is unconfigured) plus a `tie_break` dict naming the decisive factor between the chosen account and the runner-up (`tier`, `quota`, `inflight`, `transcode`, `near_tie`, `exact_tie`, `no_runner_up`) so the dashboard can surface a concrete cause without re-scoring.
- **`eggpool accounts explain` hydrates the catalog from SQLite.** The command now opens the database, runs migrations on a fresh install, and calls `ModelCatalogCache.hydrate_from_db(db)` (a new read-only helper on the cache module) to populate the in-memory model / provider / account-support tables from `models`, `provider_model_metadata`, and `account_models` rows before classification. The previous implementation constructed an empty cache and would have reported every account as ineligible even if the catalog-service shape had been right.
- **`eggpool accounts explain` no longer imports `rich`.** The undeclared `rich` dependency was replaced with plain `click.echo` columnar output. `reason_detail` strings now embed the account name, provider id, configured protocols, requested model id, and stale-window seconds so operators can act directly on the diagnosis.
- **`eggpool accounts status` now prints `routing_priority`.** The per-line output gained a `priority=N` field derived from the account's provider, alongside `provider`, `enabled`, `weight`, and the api-key-env set state.
- **`eggpool accounts explain` runs migrations on fresh installs.** The inner `_run_explain` coroutine now calls `MigrationRunner(db).run()` before hydrating `ModelCatalogCache.hydrate_from_db(db)`, so a brand-new (unmigrated) database path no longer crashes with `sqlite3.OperationalError: no such table: models` / `provider_model_metadata` / `account_models`. With no catalog rows yet, accounts surface a `no_model` verdict instead of the SQL error. The command still performs no outbound provider refresh.

### Fixed

- **Dashboard rollup filters now match request-table filters.** When buffered analytics are enabled, account-filtered summaries, unknown-account summaries, flat model-filtered timeseries, and grouped model-filtered timeseries now push filters into `usage_rollups` queries instead of accidentally returning global rollup data or falling back because the display series key did not contain the filtered model id.
- **Cross-account protocol poisoning from a partial sibling refresh.** `_provider_models` is keyed by `(model_id, provider_id)` and shared by every account that lists that provider (e.g. all `opencode-go-0001`/`-0002`/`-0003` accounts share one row per model on the `opencode-go` provider). Prior to this fix a single sibling's partial refresh — transient upstream parse error, unresolved family prefix, or a model whose protocol cannot be re-derived this cycle — produced a model entry with `protocol=None` and clobbered the previously-resolved protocol on the shared row, silently dropping every sibling account from routing even though `_account_support` still listed them. `ModelCatalogCache._preserve_resolved_protocol()` now applies a sibling-wins guard: a non-destructive `update_from_account` will keep the existing resolved protocol when the new entry's `protocol` is `None` and the prior row carried a resolved value. The destructive path (`authoritative=True AND allow_withdrawals=True`) intentionally skips the guard so operator-initiated withdrawals remain effective. `tests/unit/test_catalog_withdrawal_policy.py::test_partial_refresh_does_not_clobber_shared_provider_protocol{,multiple}` and `test_explicit_destructive_update_can_still_clear_protocol` pin the new contract.

## [0.3.5] - 2026-06-27

### Changed

- **README rewrite**: condensed the README from 870 lines to a concise, user-focused overview with quick start, CLI reference, configuration summary, API endpoints, and a documentation table linking to dedicated docs. Detailed content (deployment, providers, proxy, backup, model limits, Raspberry Pi, firewall, filesystem layout, network diagnostics) now lives in `docs/` and is linked from the README where it makes sense.

## [0.3.4] - 2026-06-27

### Fixed

- **Exclusion taxonomy empty-state**: the Routing page's doughnut chart now shows `<p class="empty">No exclusion data in this period.</p>` instead of an invisible Chart.js ring when no exclusions have been recorded in the selected period. The previous behaviour rendered a zero-data doughnut whose legend was visible but the chart itself was not, producing a "key but no graph" artefact.
- **`circuit_breaker` classification**: `SUPPRESSIVE_EXCLUSION_REASONS` now includes `circuit_breaker`, the only exclusion reason the coordinator actually writes to `exclude_reasons_json`. Previously every real-world exclusion landed in the `unknown` bucket because the frozenset only contained the legacy `circuit_open` name.
- **Catalog empty-data list is now classified `SUCCESS_EMPTY`, not `SUCCESS_AUTHORITATIVE`.** `CatalogService._fetch_and_process_account()` now distinguishes between "no model list in the response payload" (the existing `SUCCESS_EMPTY` branch on `result.response == {}`) and "model list returned but zero normalizable items after filter" (a new branch that fires when `normalize_models(...) == []` with `result.error is None`). Prior to this fix a fully empty but healthy upstream response was reported as authoritative and could mask a regression in the upstream `/v1/models` payload; the per-cycle summary line in operators' logs now correctly enumerates these as `empty=N`.

### Added

- **Sticky dashboard topbar**: `header.topbar` is `position: sticky; top: 0; z-index: 5` with a subtle backdrop blur, so the page navigation stays visible while scrolling on desktop. Mobile layout is unchanged (the topnav disclosure still wraps cleanly under 480px).
- **Footer update indicator**: periodic PyPI check (default 24h interval, 15s timeout) drives a footer pill that appears only when a newer `eggpool` release is available. The pill shows the current and latest versions side-by-side and the one-liner command (`eggpool update`) in an inline-code block. Clicking the command copies it to the clipboard via the bundled `dashboard.js` (Clipboard API with `execCommand("copy")` fallback); a transient "copied!" indicator confirms success. The new `src/eggpool/update_checker.py` module is the single source of truth for PyPI lookups — both the dashboard background task and the `eggpool update` CLI share `async_check_for_update()` so the two paths cannot drift.
- **`/api/stats/update` endpoint**: auth-gated JSON snapshot of the latest `UpdateChecker` state (`current_version`, `latest_version`, `update_available`, `last_checked_at`, `last_error`). Returns an empty payload if the checker has not yet produced a snapshot. Always auth-gated regardless of `dashboard.public`.
- **Runtime dispatch overhead and load metrics**: `DispatchOverheadRecorder` (`src/eggpool/runtime_dispatch.py`) records `time.perf_counter_ns() - context.started_monotonic_ns` immediately before `client.send(...)` in both `_execute_non_streaming` and `_execute_streaming`, on every upstream attempt (retries included). Bounded `deque(maxlen=100)`, thread-safe, integer-nanosecond storage — no body, model ID, account name, auth header, or client IP ever enters the buffer. `RuntimeMetricsService.snapshot()` gains two top-level sections: `dispatch_overhead` (avg/min/max/p50/p95 over the last 100 attempts) and `load` (`os.getloadavg` 1m/5m/15m + normalized per-core; `available: false` on platforms without it). The Runtime dashboard drops the configured-thread and process-count cards in favor of `Active threads`, `Load average`, and `Dispatch overhead`; process-count anomalies surface as a warning-only panel. `eggpool runtime-status` and `docs/deployment.md` document the new metrics.

## [0.3.0] - 2026-06-25

### Added

- **Daemon mode**: `eggpool serve --daemon` spawns a detached supervisor
  and returns the shell promptly. The child runs the normal foreground
  `serve` command (Granian supervisor + worker); `--daemon` is never
  forwarded. Flags: `--log-file PATH`, `--quiet`, `--as-root`. Default
  log destination is `~/.local/state/eggpool/eggpool.log`.
- **Fast-path CLI**: `eggpool ensure-running` and `eggpool croncheck`
  are dispatched without importing Click via `eggpool.fastcli`. Both
  modules are stdlib-only, keeping cron watchdog ticks cheap on
  Raspberry Pi-class hardware.
- **`eggpool runtime-status`**: compact terminal health summary from
  the running server (process topology, memory, background tasks,
  database health, in-flight requests). Supports `--json` for
  scripting.
- **Grouped timeseries dashboard**: stacked-bar chart on `/timeseries`
  with groupable dimensions (`provider_model`, `provider`, `model`,
  `account`), top-N + Other folding, per-bucket detail table, and
  interactive controls for period, bucket, group_by, metric, and
  limit. Backed by `/api/timeseries/grouped`.
- **Metrics dashboard**: reliability page (attempt success/retry
  breakdown, `retry_category` distribution, pending health, operational
  events), routing page (per-`(model, provider)` decision aggregates,
  account selection counts, exclusion taxonomy), traces page
  (auth-gated recent request metadata), latency phase decomposition
  (`upstream_connect_ms`, `upstream_read_ms`, `coordinator_overhead_ms`).
- **CSS tooltip system**: pure-CSS `[data-tooltip]` bubbles on heatmap
  cells, column headers, topbar controls, and status badges. No
  JavaScript; survives overview auto-refresh `innerHTML` swap.
- **Upstream-authoritative suppression**: local quota estimates are
  advisory by default (`local_quota_mode = "score_only"`). Above-capacity
  accounts stay eligible; only upstream-observed failures (429/402/5xx/auth)
  and explicit operator disablement suppress routing. Opt in to legacy
  behavior via `local_quota_mode = "hard_cap"`.
- **Runtime/ops metrics**: `/api/stats/runtime` endpoint exposes
  process topology, memory, background task state, database health,
  and in-flight request counts. `/runtime` dashboard page renders
  these metrics.
- **Attempt analytics**: per-attempt aggregates including latency
  percentiles, byte totals, retry rate, and `retry_category`
  distribution. Every `request_attempts` row carries
  `provider_id/model_id/protocol/retry_category/release_reason/bytes_received/latency_ms/streamed/is_retry_outcome`.
- **Routing analytics**: per-`(model, provider)` decision aggregates,
  account-level selection counts, and per-`(account, reason)` exclusion
  counts. Every routing decision persisted to `routing_decisions` in
  the same transaction as the `request_attempts` INSERT.
- **Operational health**: `crash_recovery`, `stale_request_finalizer`,
  and `reservation_reconcile` safety-net events recorded as
  `operational_events` rows.
- **Pricing provenance**: `source_detail` and `source_confidence`
  columns on `model_price_snapshots` for dashboard attribution.
  Migration `0031_price_snapshot_provenance.sql`.
- **Pricing alias registry**: maps upstream model IDs to external
  catalog IDs with `exact`/`curated_alias`/`ambiguous_skip` confidence.
  Migration `0030_model_pricing_aliases.sql`. Seeded idempotently at
  startup.
- **Install/deploy simplification**: `eggpool deploy systemd --install`
  personal mode auto-detects user, binary, and config paths.
  `eggpool deploy backup-cron` and `eggpool deploy all` for complete
  lifecycle management.
- `eggpool stats recompute-costs [--dry-run|--apply] [--limit N]`
  operator escape hatch for fixing inflated cost totals after resolver
  upgrades.
- `eggpool init-config` writes bundled `config.example.toml` to
  current directory or target path.

### Fixed

- 503 saturation after several minutes of streaming load. Streaming
  request finalization is now wrapped in
  `asyncio.shield(asyncio.wait_for(..., timeout=10))` so ASGI task
  cancellation cannot kill the finalizer while it holds the SQLite
  connection lock. A periodic `stale_request_finalizer` background
  task force-finalizes any request that has been `pending` longer than
  `upstream.read_timeout_s` and reconciles the in-memory active-count
  and quota-reservation caches. Startup `_crash_recovery` no longer
  time-gates its sweep — a process restart is treated as a definitive
  boundary, so every leaked pending request and every active
  reservation from the previous process is recovered on boot.
- MiMo-style cost inflation via provider-aware pricing resolution.
  The resolver now correctly handles cached-token-heavy models where
  upstream metadata reports different pricing than the external catalog.
- Stale `format_tokens` assertion after unit-scaling rewrite.
- MiniMax and GeneralCompute provider contract alignment: auth headers,
  URL composition, and static model seeding now match the documented
  contracts.

### Changed

- `eggpool serve` runs as a single supervisor process invoking Granian
  with `workers=1`. The supervisor owns the PID file; the FastAPI
  lifespan no longer touches it.
- `eggpool restart` delegates to `runtime.restart_server` instead of
  inlining subprocess logic.
- AGENTS.md trimmed to point to skills for details; CLI commands
  table expanded to cover all 35+ commands.

## [0.2.2] - 2026-06-25

### Fixed

- Catalog no longer accumulates orphans when an upstream provider
  withdraws a model. `ModelCatalogCache.update_from_account` now
  records the per-account `(model_id, provider_id)` keys it
  advertises and clears stale per-provider rows on the next
  refresh; `prune_unused()` drops entries from `_models` and
  `_account_support` that have no remaining reference, and
  `CatalogService.refresh()` calls it after every per-account
  gather. The "Skipping unresolved model during catalog
  persistence" warning now fires once per model id per process
  and is demoted to DEBUG on subsequent cycles, so a persistent
  unresolved upstream name no longer spams the log.
- A new reconciliation pass runs at the end of
  `_persist_catalog` to align the durable catalog with the live
  cache. Models that are no longer advertised by any account are
  deleted; rows with historical request or reservation history
  are relinked to a shared `__deprecated__` placeholder while
  the original id is preserved in the new
  `requests.original_model_id` and `reservations.original_model_id`
  columns. Orphan `provider_model_metadata` rows and disabled
  `account_models` rows with no request history are also
  removed. Migration `0023_deprecated_model_placeholder.sql`
  inserts the placeholder and adds the two new columns.
  Stats queries use `COALESCE(original_model_id, model_id)` so
  dashboard widgets continue to attribute historical usage to
  the real model name.

## [0.2.1] - 2026-06-24

### Fixed

- `eggpool serve` returning 500 with `TypeError: 'NoneType' object is not
  callable` on Python 3.14 / spawn-based multiprocessing start methods.
  Granian workers re-import `eggpool.cli` in a fresh interpreter, so the
  module-level `_app` set by the parent process was `None` in the worker
  and the `target_loader` returned `None` as the ASGI callback. `_app_loader`
  now rebuilds the `FastAPI` app from the config path inside each worker.
  Follow-up to the [0.1.4] module-level loader fix.

## [0.2.0] - 2026-06-24

### Added

- `eggpool backup` CLI command that bundles `config.toml`, `.env`, and the
  SQLite database (with `-wal`/`-shm`) into a timestamped `.zip` archive.
  Default location is `~/backups/eggpool/`; override with `--output-dir`.
  Honor `XDG_BACKUP_HOME` for the default.
- `eggpool recover [path]` CLI command that restores a backup archive. With
  no path, opens an interactive `TerminalMenu` selector over the default
  backup directory. Stages restored files alongside the current ones and
  rolls back on failure.
- `eggpool uninstall` CLI command that detects the install method
  (`pipx` / `uv tool` / `source` / `manual`) and removes the binary,
  active config, `.env`, database, and shell-rc entries. Supports
  `--yes`, `--keep-config`, `--keep-data`, and `--keep-path`. Prints
  instructions for manual removal of systemd, logrotate, and cron
  artifacts (these are never removed automatically).
- New `eggpool.lifecycle` module (`backup`, `uninstall`, `__init__`)
  housing the lifecycle helpers.

## [0.1.7] - 2026-06-24

### Changed

- Install script fallback (no pipx) now uses `uv tool install .` instead
  of `uv sync`, so `eggpool` works as a bare command from any directory
  after install — matching the pipx experience. Adds `uv tool update-shell`
  to persist `~/.local/bin` on PATH.
- Post-install prompt (`install_prompt.py`) uses bare `eggpool --config`
  when the command is on PATH; falls back to `uv run --directory` when
  not yet available. Prints an actionable error when neither is present.
- Install instructions (README, deployment docs) updated to reflect bare
  `eggpool --config <path>` invocation pattern.

## [0.1.6] - 2026-06-23

### Fixed

- `eggpool serve` and `eggpool check-config` now suggest running
  `eggpool onboard` or `eggpool connect` when the config file is missing,
  instead of showing a bare error.

## [0.1.5] - 2026-06-23

### Fixed

- Install script now caps Python version at 3.14. Pyo3 (used by Granian)
  does not yet support Python 3.15.

## [0.1.4] - 2026-06-23

### Fixed

- Fix `eggpool serve` crash on Linux/macOS: Granian worker processes
  failed to start due to unpicklable local closure in `target_loader`.
  Moved `_app_loader` to module level for multiprocessing compatibility.
- Install script now invokes pipx through the detected Python version
  (`python3.x -m pipx`) to avoid using the wrong interpreter when
  system Python differs from the detected version.

## [0.1.3] - 2026-06-23

### Changed

- `eggpool onboard` now creates a minimal config and generates a server
  API key on fresh installs, eliminating the need for `init-config`.
- Install script recommends `eggpool onboard` instead of `init-config`.
- `init-config` shows a helpful warning when config exists, recommending
  `eggpool onboard` for provider setup.

### Fixed

- Onboard flow now works deterministically on fresh installs without
  requiring manual config creation first.

## [0.1.2] - 2026-06-23

### Fixed

- Create minimal config when `config.toml` is missing during `eggpool
  onboard`, so fresh installs no longer fail with "Failed to update config".
- Fix `update` command misidentifying source installs as pipx (causing
  wrong upgrade method).

### Changed

- Add `--install` flag to `deploy` subcommands for automated setup.
- Rewrite deployment docs with personal-use and production sections.

## [0.1.1] - 2026-06-23

### Added

- `eggpool deploy` subcommands: `systemd`, `logrotate`, `cron`, `all`.
- Dynamic deploy snippets based on detected install paths.

## [0.1.0] - 2026-06-23

### Added

- Multi-provider aggregation across OpenAI- and Anthropic-compatible
  upstreams with quota-aware routing.
- SQLite-backed request, token, latency, error, and cost statistics.
- Multi-page HTML dashboard (overview, accounts, models, latency, pings,
  events, timeseries, bandwidth) with 50+ Halloy themes.
- CLI commands: `serve`, `check-config`, `migrate`, `onboard`,
  `connect`, `connect list`, `logout`, `accounts list`,
  `accounts status`, `models refresh`, `db vacuum`, `dashboard public`,
  `rehash`, `restart`, `stop`, `update`, `getkey`, `newkey`, `edit`,
  `configsetup opencode`, `configsetup claude-code`, `set`,
  `init-config`, and the `deploy` group (`systemd`, `logrotate`,
  `cron`, `all`).
- Operational scripts: `install.sh`, `install_prompt.py`,
  `check_database.py`, `smoke_test.py`, `verify_upstream_auth.py`.

### Notes

- See the README and `docs/deployment.md` for install, configuration,
  and deployment.
