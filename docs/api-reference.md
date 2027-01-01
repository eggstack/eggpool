# API Reference

EggPool exposes OpenAI Chat Completions- and Anthropic Messages-compatible paths, plus internal diagnostic endpoints.

## Chat Completions & Anthropic Messages

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/v1/models` | List models visible to the authenticated principal; managed users see only models allowed by their effective policy |
| `GET` | `/api/user-budget` | Authenticated user rules and bounded usage; admins may add `?user_id=<id>` to inspect one user |
| `POST` | `/v1/chat/completions` | OpenAI Chat Completions-compatible requests |
| `POST` | `/v1/embeddings` | Bounded OpenAI-compatible text embeddings for explicitly qualified provider/model pairs |
| `POST` | `/v1/responses` | Stateless OpenAI Responses-compatible requests; canonical adaptation is allowed to eligible upstream surfaces |
| `POST` | `/v1/responses/compact` | Bounded remote-compaction operation returning replacement history/checkpoint material; native compact-capable upstreams only, otherwise rejected before submission with `501` and the code `remote_compaction_unsupported` |
| `POST` | `/v1/messages` | Anthropic Messages-compatible requests |

Every post-admission inference response carries `X-EggPool-Request-Id`: the
instance's own identifier for the logical request, at most 128 characters.
It is the identifier the member's own request log shows, so a client can
correlate a response with the row that recorded it. The same response also
carries `X-Proxy-Request-Id`, the compatibility alias the gateway has always
written; both names carry the same identifier, so a client that reads either
name reads the identifier the call was recorded under. A client-supplied copy
of either name is not forwarded upstream and never replaces the instance's own
identifier.

The compact endpoint is a distinct operation, not an ordinary Responses
alias. It shares the stateless Responses contract (`store` may be omitted or
false; `store: true`, continuation references, and background execution are
rejected) and is always finite (`stream: true` is rejected). Only upstreams
whose provider surface opts in with `supports_remote_compaction_v1 = true`
plus a `compact_path_template` are eligible; without a qualified native
target the request fails before upstream submission. There is no translated
compaction fallback. Current Codex custom providers default to local
compaction, so remote compaction is not required for normal Codex operation.

`POST /v1/embeddings` accepts a non-empty `input` string or array of strings,
an exact concrete `model`, optional positive `dimensions` (maximum 8192), and
optional `encoding_format: "float"` or `"base64"` (default `"float"`). Base64
responses encode each finite float32 vector as little-endian bytes. Requests
are capped at 64 KiB, 32 inputs, 16 KiB per item, and 64 KiB total UTF-8 input.
The response is finite JSON with one vector per input, contiguous zero-based
indices, and a consistent vector size. EggPool sorts rows by index and returns
the requested client model ID. Token-ID inputs, extra request fields, virtual
model aliases, image inputs, streaming, and guessed provider routes are
unsupported.

An operator must configure both `embedding_models` (an exact model-ID
allowlist) and `embeddings_path` on a provider. Chat support alone never
qualifies a model. Without an eligible configured pair, the request fails with
`501 embeddings_unsupported` before any provider attempt. Normal authentication,
model policy, hard budgets, health, quota, and request finalization still apply.
Input and vector content are not persisted or logged. Upstream usage is passed
through when valid; if absent, it stays absent and usage counters remain
unknown. See [providers](providers.md) for the operator configuration example.

**Capability requirement.** Remote compaction is an operator-configured
provider wire surface fact, not a bundled one. A provider qualifies only when
its `wire_surfaces` entry for `openai_responses` sets
`supports_remote_compaction_v1 = true` and supplies a `compact_path_template`.
No bundled provider profile advertises the capability.

**Failure outcomes.** A compact request against an installation with no
eligible provider surface advertising the capability fails with
`501 Not Implemented` and the error code `remote_compaction_unsupported`. That
body names only the configuration keys an operator must set; it carries no
account name, credential material, provider secret configuration, or request
body material. A capability failure consumes no provider attempt, no quota
reservation, and no durable attribution row. A compact request that fails for another reason, such as no eligible account
serving the requested model, keeps the ordinary `503 Service Unavailable`
selection failure. This distinguishes a missing capability from a missing
account. See
[Stateless Responses](stateless-responses.md).

**Money refusals.** Two inference-path refusals are about money, and they are
different from each other. A request that neither the member's plan allowance
nor their prepaid balance can fund is refused with `402` and the code
`insufficient_balance`, and the body may carry a `topup_hint_microdollars`
figure. A request for a model the operator has not priced is refused with
`409` and the code `model_not_priced` under
`[billing].allowance_accounting = true`; that body carries no amount, no
model id, and no top-up hint, because a member cannot fix it. A model priced
explicitly at zero is free rather than unpriced: it is admitted to a member
with no balance and settles at zero. Both refusals are answered before any
upstream submission, write no request or attempt row, and do not mark a
provider unhealthy.

**Overload boundary.** When a PostgreSQL pool is saturated or the driver
classifies busy/serialization, a direct publication or finite/stream
finalization failure answers `503 Service Unavailable` with `Retry-After: 5`
and the stable code `service_busy` in the same OpenAI or Messages envelope.
Generic database errors, SQLite busy, injected faults, and compensation
failures keep their existing status and carry no `Retry-After`. The body never
contains a database operation, DSN, SQLSTATE, or raw error detail, and the
retry hint is advisory rather than a guarantee. See
[deployment](deployment.md) for the operator scaling and overload boundaries.

`/v1/models` remains the standard OpenAI-compatible model-list contract. Each
entry carries only `id`, `object`, `owned_by`, and `name` (`object` is
`"model"`). There is no `eggpool` extension object and no virtual, capability,
limit, or routing-priority field. It is not a Codex-private remote catalog and
does not claim Codex reasoning, context, shell, or tool metadata. Rich metadata
stays on authenticated `/api/integrations/v1/profile` and on the console and
public model pages.

`GET /api/integrations/v1/profile` is the separately versioned EggPool-specific
surface for remote setup. It returns the same conservative provider-neutral
projection as local `configsetup` with a normalized advertised `base_url`,
deterministic public-ID ordering, and a canonical-content `revision`
fingerprint (not timestamps). It is authenticated even when the dashboard is
public, sends `Cache-Control: private, max-age=0, must-revalidate` plus
`ETag: "<revision>"` (`If-None-Match` → `304`), performs no catalog refresh or
upstream request, and uses bounded generic errors (`401`/`403` auth, `503`
unavailable with no internal body).

Configured virtual model routers are included in `/v1/models` as standard
model objects with the same four fields, `owned_by = "eggpool"`, and `name`
equal to the identifier. They do not expose selector prompts, route
descriptions, affinity state, prices, or concrete target capabilities. A
virtual request is resolved to a concrete model before normal context,
capability, transcoding, provider, account, and retry handling; only the
resolved concrete model is sent upstream.

`X-EggPool-Route-Session: <opaque-stable-id>` is an optional EggPool-local
header. On sticky virtual routers it provides the strongest cross-request
affinity signal, especially for stateless Responses calls. It is hashed for
the bounded process-local cache and is never persisted, logged, used as a
metric label, or forwarded upstream. See [Model routing](model-routing.md).

## Health & Readiness

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/v1/healthz` | Liveness check |
| `GET` | `/v1/readyz` | Readiness check |
| `GET` | `/api/status` | Authenticated compact proxy/provider health snapshot (`schema_version: 1`; no outbound provider probes) |
| `GET` | `/api/integrations/v1/profile` | Authenticated versioned sanitized integration profile (`schema_version: 1`, deterministic `revision`/ETag, bounded, no credentials) |

## Public site

These pages are unauthenticated only under an operator-public deployment profile. A `local`
profile does not mount them.

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/site` | Public home page |
| `GET` | `/site/stats` | Public statistics with a closed caller-selected period; invalid supplied periods answer `400`, and the per-IP read budget answers `429` when exhausted |
| `GET` | `/site/models` | Public directory of the models this instance publishes; the operator's declared offering intersected with the models the instance can serve |
| `GET` | `/site/models/{model_id}` | Published per-model page; the model must be in the operator's declared offering and currently servable, and it has a page even when it carried no traffic |
| `GET` | `/site/models/compare` | Comparison of two published models; the visitor chooses the pair from two bounded selects, the default pair is the first two published, and the canonical is the unfiltered path |
| `GET` | `/site/pricing` | Public pricing: published plan offers and the active tariff's per-model rates |
| `GET` | `/site/about` | Public about page |
| `GET` | `/site/faq` | Public frequently asked questions |
| `GET` | `/site/terms` | Public terms page |
| `GET` | `/site/privacy` | Public privacy page |
| `GET` | `/site/quickstart` | Public quickstart page |
| `GET` | `/site/pages/{slug}` | An operator-authored Markdown page; `404` when the slug names no published page |
| `GET` | `/site/docs` | Code-owned documentation index |
| `GET` | `/site/docs/quickstart` | Code-owned `quickstart` documentation topic, titled *Endpoint quickstart* |
| `GET` | `/site/docs/api` | Code-owned `api` documentation topic |
| `GET` | `/site/docs/clients` | Code-owned `clients` documentation topic |
| `GET` | `/site/docs/models` | Code-owned `models` documentation topic |
| `GET` | `/site/docs/limits` | Code-owned `limits` documentation topic |
| `GET` | `/site/docs/troubleshooting` | Code-owned `troubleshooting` documentation topic |
| `GET` | `/site/robots.txt` | Code-owned crawler policy: the public prefix is allowed, everything else is disallowed |
| `GET` | `/site/sitemap.xml` | Code-owned sitemap of the mounted public pages; `404` when the operator declared no origin |

The stored `/site/quickstart` page and the code-owned `/site/docs/quickstart` topic are
different destinations and carry different titles: the stored page is titled *Quickstart*,
and the code-owned topic is titled *Endpoint quickstart*. A visitor never meets two
entries with one name on the same page.

Documentation paths are exact routes, not a `/site/docs/*` prefix. An unknown topic slug gets the same generic response as any other nonexistent path: `401` with `{"detail":"Sign in required"}` on a managed instance, or `404` with an empty body on a legacy-unmigrated instance. Neither case serves the public shell or a styled 404 page.

An operator's own pages live in one bounded namespace: `/site/pages/{slug}`, where the slug is a single lower-case kebab-case token of at most 64 characters. The path carries exactly one segment, so `/site/pages/` and `/site/pages/a/b` are not public paths, and a slug outside that grammar is refused by the same gate as any other unauthenticated path. A withdrawn page and a slug no page names both answer `404`. The documentation section stays code-owned: an operator page never appears in the documentation index and never joins the eight fixed pages.

### Discovery metadata and the declared origin

Every public page states a meta description. A canonical link, the Open Graph and Twitter
tags that accompany it, and every URL in the two discovery documents come from one origin:
`[registration].base_url`, the leaf that already exists because a verification link must not
be built from the request's `Host` header. A canonical has the same reason, so the header is
never reflected — a caller-controlled header in a canonical is a cache-poisoning vector for
any proxy in front of the instance.

| Situation | Description tag | Canonical and social tags | `/site/sitemap.xml` |
|---|---|---|---|
| `[registration].base_url` set | Present | Present | Served |
| unset | Present | Omitted entirely | `404` |

`/site/robots.txt` is served in both cases. It allows `/site` and disallows the rest, so the
console, the API, and the asset routes are excluded by the root rather than named, and a
`Sitemap:` line appears only when an origin is declared. The sitemap lists only what the
instance publishes — each enabled stored page at its own route, the documentation index, and
the six code-owned topics — as one absolute URL each. An operator's own legal document on
another origin is linked, never listed.

Documentation and landing-page examples carry `{origin}` where a host belongs, and the
renderer substitutes the declared origin. An instance that declared none shows that stand-in
rather than a domain that belongs to nobody. A page whose operator supplied no favicon is
served one from `/site/static/favicon/brand`, a code-owned digest on the same route as an
operator icon: the public policy is `img-src 'self'`, so an embedded `data:` icon would be
refused by the policy that keeps the surface script-free.

The public-site appearance is edited in the administrator console at `/admin/site`
(“Public site content”). Its theme picker has three stored states: **Public default** (the
code-owned palette: an empty value), **Match the console theme** (the stored value `console`,
which follows `[dashboard].theme`), and a bundled theme name. A stored name that is none of
those normalises to **Public default** rather than to the console's theme. The color fields are:

| Field | Role | Inherited baseline |
|---|---|---|
| `primary_color` | Filled primary action | Configured `[public_site].primary_color` |
| `accent_color` | Links, secondary action, and status rule | Configured `[public_site].accent_color` |
| `page_color` | Page canvas | Active public theme |
| `surface_color` | Card surface | Active public theme |
| `surface_alt_color` | Tinted surface, including metric tiles, table headers, and code blocks | Active public theme |
| `text_color` | Body text | Active public theme |
| `muted_color` | Secondary text | Active public theme |
| `border_color` | Hairline between surfaces | Active public theme |

A stored value wins over its baseline; an absent value inherits, and an empty field clears
the override. A theme-projected neutral role is capped at 12% saturation before it seeds the
public palette, because a body colour saturated enough for a dense console is not a reading
surface; a stored colour is never capped. The editor's “Inherited baseline” hints show the color the page actually
renders. Every stored color is a seed for the same readability derivation used for theme
colors: readable choices are emitted unchanged, while a seed that would ship unreadable is
adjusted against the surfaces where its role is used. The appearance is read from stored
state per public-page request, so a save takes effect on the next request without a restart
or a new configuration leaf. The landing page does not publish statistics. `/site/stats` presents one
visitor-selected trailing period from a closed, code-owned list, with the default
`7d`, alongside disclosure panels whose own windows are stated below. The route
remains behind the unchanged per-peer read budget.

### Public pricing

`/site/pricing` publishes two projections and no policy.

The **offer** is every plan whose `listed_publicly` flag is set, authored at `/admin/plans` or
with `eggpool users plan create|update`. A published plan carries its name, description, price,
and interval, and for each limit its model scope, window, and request, token, concurrency, and
spend caps. A spend cap is rendered as a usage cap because it is what a buyer compares, not an
amount owed. `policy_profile_id` and `enforcement` are never selected or rendered.

The **rates** are the highest `billing_tariff_revisions` revision, one row per model, with the
input, output, cache-read, and cache-write price per million tokens and a free marker. The
provider is omitted: routing is load-based, so a visitor cannot choose a cheaper provider, and
a name with no choice behind it would mislead. When providers disagree on a component within
that revision, the published value is the highest and the row is marked as an upper bound.

Both projections are read per request, so an edit is live on the next request without a
restart. There is no configuration leaf for a price and no second store.

### Public statistics

`/site/stats` shows one trailing period, selected by the visitor, plus disclosure
panels whose own windows are stated. A native `<select>` in a plain GET form
submits `?period=<token>`. The token grammar is a decimal count of one to three
digits followed by lowercase `h` or `d`. The supported range is from `1h`
through `30d`, and the only accepted values are `1h`, `6h`, `12h`, `24h`,
`2d`, `7d`, `14d`, and `30d`. Without a `period` parameter the page uses the
trailing `7d` default. A supplied empty, malformed, unknown, or out-of-range
token is refused with HTTP `400`, publishes no figure, and is never replaced
with the default. The period is the only caller-controlled input: no other
query parameter changes a window, a granularity, or the series bound.

The period span alone chooses the traffic store and series granularity.
Periods up to and including 24 hours (`1h`, `6h`, `12h`, `24h`) read request
rows and use an hourly series. Longer periods (`2d`, `7d`, `14d`, `30d`) read
flushed aggregates and use a daily series. The traffic projection carries
request and error counts, input, output, cache-read and cache-write tokens,
cache-read share, output tokens per second, the distinct-model count, and up
to 25 busiest-model rows for the selected period. Per-model rows retain input
and output token totals and their share of the window, cache-read and
cache-write counts, cache-read share, and mean upstream latency; the ranked
leaderboard repeats those values above the full table, and the methodology
explains each figure's window and source. The trailing `7d` view also keeps its
fixed comparison with the preceding seven days; a model with no traffic in
that comparison period has no change figure. The aggregate-backed view states
its freshness because its rows are flushed periodically. The cache is keyed by
period; its sixty-second lifetime and single-flight refresh are unchanged, as
is the read budget of sixty admissions per peer IP in sixty seconds.

The cache-read share is cache-read tokens divided by canonical prompt tokens
(uncached input tokens plus cache-read tokens), and is never called a hit
rate. Rows written before the canonical convention already include cache
reads in their input count, so a mixed window understates the share for those
rows. The native metric radio
group still chooses among requests, errors, input tokens, and output tokens
for the chart; it changes no URL state and does not select a period. The
chart's aligned table carries every published figure as text, and its pointer
and keyboard-focus details and cross-highlighting change emphasis, not content.

**Unique members.** This panel covers the trailing 24 hours and counts
distinct member identities. Requests without a member identity, including
shared-key traffic, are excluded, and the page states that exclusion. When
fewer than five distinct members are present, the number is withheld with the
privacy reason; member rows and identities are not published.

**Weekly retention.** This panel covers the trailing 30 days, with a cohort
drawn from the first seven days. It states the cohort size and the full
window; retention means a cohort member makes a later request in the same
30-day window. A cohort smaller than five members is withheld with the reason.

**Provider share.** This panel covers the selected period only for
aggregate-backed periods (`2d`, `7d`, `14d`, and `30d`) and measures each
provider's share of that period's requests. A provider below one percent is
grouped into one *Other providers* row; exactly one percent may be named.

**Author share.** This panel covers the selected period. The operator's
`[public_stats].model_authors` mapping assigns authors to models; it is applied
when the page is rendered, never inferred from an identifier, provider, or
catalogue metadata. Models without a mapping contribute to exactly one
*Unmapped models* row.

**Geography.** This panel covers the selected period only for request-backed
periods (`1h`, `6h`, `12h`, and `24h`) and publishes country granularity
only. A country with fewer than five requests in the period is grouped into
one *Other countries* row.

**Benchmark scores.** Scores appear in their own panel, separate from traffic
figures. Each published score names the party that produced it and states the
observation's age; the page says a third party's evaluation is not a
measurement of this instance's traffic. A model whose operator hid its
benchmark sources publishes no score.

**Time to first token.** When `24h` is selected, the request-backed window
publishes exact p50 and p99. When `30d` is selected, the aggregate-backed
window publishes estimated p50 and p99 from the flushed latency histogram and
states the histogram's widest finite bucket, 5,000 ms, as its resolution. A
figure read from a bounded band is that band's upper bound, so the true value
lies at or below it. A quantile whose observations fall in the histogram's
open-ended band has no upper bound, so its figure is published as a lower
bound and marked as one, and the resolution does not bound it. These
percentiles have separate headings and are never blended. Other periods
publish neither percentile. A thirty-day histogram with no observations
publishes neither percentile and names the absence as the reason.

The page remains server-rendered and runs no program: no script, third-party
asset, web font, or client-side request. The public content security policy
is unchanged.

### Public model pages

`GET /site/models` lists the models this instance publishes, in the operator's
declared order, with a compact fact line. The published set is the operator's
declared offering intersected with the models the instance can actually serve;
it is never derived from the catalogue, from discovery, or from traffic, so an
empty declaration publishes nothing and the directory renders its empty state.

`GET /site/models/{model_id}` serves a model page only when the model is in
that published set. A published model that carried no traffic still has a
page, and the page states that the window carried no traffic rather than
showing zeroes. An unknown identifier receives the same uniform not-found
response as any other unknown path and is never reflected into the page.

`GET /site/models/compare` compares two published models. The page carries two
bounded selects over the published vocabulary; the visitor chooses the pair,
and the default pair is the first two published models in the operator's order.
A pair naming a model the instance does not publish falls back to the default
and is never reflected. The comparison's only caller-controlled input is that
bounded pair, and the canonical is the unfiltered path. All three routes are
mounted only under an operator-public deployment profile, and they reuse
published model figures with their window labels and disclosure limits.

## Stats & Diagnostics

| Method | Path | Auth | Description |
|--------|------|------|-------------|
| `GET` | `/api/stats/summary` | Dashboard-gated (`?period=1h\|24h\|7d\|30d`) | Aggregate request stats (counts, tokens, cost, latency) |
| `GET` | `/api/stats/transcoding` | Dashboard-gated (`?period=1h\|24h\|7d\|30d`) | Native/transcoded request counts, the `client→upstream` breakdown, and a bounded loss-warning summary |
| `GET` | `/api/stats/cache-observability` | Dashboard-gated (`?period=1h\|24h\|7d\|30d`) | Cache-counter coverage and known-only token ratios |
| `GET` | `/api/stats/canonical-request-segmentation` | Dashboard-gated (`?period=1h\|24h\|7d\|30d`) | Segmentation status and scalar token/byte totals |
| `GET` | `/api/stats/cache-stability` | Dashboard-gated (`?period=1h\|24h\|7d\|30d`) | Persisted transcoded request count; in-memory boundary detail is unavailable |
| `GET` | `/api/stats/request-shaping` | Dashboard-gated (`?period=1h\|24h\|7d\|30d`) | Cache coverage, segmentation counts, and reporting-only routing guardrails |
| `GET` | `/api/timeseries` | Dashboard-gated (`?period=1h\|24h\|7d\|30d`) | Bounded request/usage buckets for the dashboard chart |
| `GET` | `/api/timeseries/grouped` | Dashboard-gated (`period`, `group_by=provider_model\|provider\|model\|account`, bounded `limit`; `metric` retained for compatibility) | Grouped request-count chart series and bucket totals |
| `GET` | `/api/stats/runtime` | Always key | Runtime metrics, routing guardrails, background task summaries, stream diagnostics, and bounded `finalization_supervisor` and `database_pool` snapshots |
| `GET` | `/api/stats/update` | Always key | Release update-check status |

The runtime response keeps its additive diagnostics shape: `finalization_supervisor`
is a bounded scalar object (`active_jobs`, `waiting_registrations`, `capacity`,
`capacity_waits`, `abandoned_registrations`, `refused_registrations`,
`failed_jobs`, `last_failure_present`) or `null` when no active generation
exists, and `database_pool` is a bounded scalar object (`capacity`, `in_use`,
`idle`, `acquire_count`, `wait_count`, `wait_total_ms`, `wait_max_ms`) or
`null` for SQLite or a build without the `postgres` feature. Neither projection
exposes raw failure text, identifiers, credentials, or connection details. When
present, `runtime_manager.startup_recovery` also carries the additive scalar
`billing_splits_released` count; the persisted `crash_recovery` operational-event
JSON keeps its existing keys.

Both timeseries endpoints measure time to first token over the same
population and the same storage layer: the raw request table, averaged over
the streamed requests that carry a first-byte observation. The grouped
endpoint's `avg_ttft_ms` is the average over that same population, so the
two endpoints report an equal first-byte average for the same data and
filters.

`/api/stats/transcoding` and `eggpool stats transcoding` report the same
counts. Both cover the finalized requests of the selected period: a pending
request has no upstream protocol yet, so it is neither a native nor a
transcoded observation. A request is transcoded when the protocol its client
spoke differs from the protocol it was finally sent with, and the
`per_direction` object breaks those requests down per `client→upstream`
direction.

Other backoff/model-info/network/event projections remain HTML-only:
account backoffs, model-info detail, per-model/account roll-ups, latency and
bandwidth breakdowns, and event views are rendered server-side into the
dashboard HTML pages below, not served as JSON. `eggpool accounts status`,
`eggpool status`, and `eggpool runtime-status` expose the same facts on the
CLI without HTTP.

## Dashboard

When `[dashboard].enabled = true`, a multi-page dashboard is served at `/`
(overview, accounts, models, latency, events, timeseries, bandwidth, pings,
reliability, routing, traces, runtime, cache). Under an operator-public
deployment profile that root is also the public front door: a visitor who is
not a signed-in operator is served the public home page there, and a signed-in
operator session still receives the overview. Pages render server-side HTML;
chart APIs are `/api/stats/summary`, `/api/timeseries`, and
`/api/timeseries/grouped`. Runtime/cache statistics are also available from
the five dashboard-gated `/api/stats/{transcoding,cache-observability,canonical-request-segmentation,cache-stability,request-shaping}` routes. Ratios are null when their denominator is not measured, and the cache projection publishes no hit-rate figure: its cache-read ratio is the canonical share, whose denominator is the persisted canonical prompt size. The dashboard is public
and read-only by default (`[dashboard].public = true`): browsers render pages
without an API key. Set `public = false` (or `eggpool dashboard public --off`)
to require the key there too.

## Request Body Limits

Request ingestion is bounded by `[server].max_request_body_bytes` (default 10 MiB). Provider document and image limits remain additional constraints; they never raise the whole-request ceiling. Oversized bodies are rejected before JSON parsing or transcoding. The field is live-reloadable with `eggpool rehash`.

## Authentication

In `legacy_unmigrated`, the shared server key keeps its legacy behavior. After
local identity initialization, inference uses per-user agent tokens and
browser sessions; the legacy key is retired. Agent-token scopes are enforced
for these paths only:

| Scope | Paths |
|---|---|
| `inference` | `POST /v1/chat/completions`, `POST /v1/messages`, `POST /v1/responses`, `POST /v1/responses/compact`, `POST /v1/embeddings`, `GET /api/user-budget` |
| `discovery` | `GET /v1/models` |
| `integrations` | `GET /api/integrations/v1/profile` |

Current issuance grants all three scopes. A missing required scope returns
HTTP 403 with `detail.code = "required_scope_missing"`; the response does not
echo scope values. Unknown `/v1/*` paths remain ordinary route-level 404s.
Browser sessions and the legacy shared key are outside this agent-token scope
gate; existing browser-session access to `/api/user-budget` is unchanged.
Agent tokens do not grant dashboard or account access. Browser sessions
authenticate the web surface, with CSRF proof required for state-changing
requests. In managed mode, `[dashboard].public` does not make dashboard or
`/api/*` data public. Health, readiness, login, and static assets are
unauthenticated. See [deployment](deployment.md) and [firewall](firewall.md)
for operator-managed HTTPS termination, trusted proxy, and loopback guidance.
Managed users receive policy-filtered model discovery, and runtime dispatch
enforces the same rules even when a client submits a hidden model manually.
The integration profile's ETag includes the policy revision so client caches
refresh after an administrator changes model access.

EggPool does not execute tools. Chat Completions, Responses, Messages, and
compact return tool calls to the client. `POST /api/tools/v1/mcp` and
`POST /api/agent/v1/run` are not routed. New personal tokens are not issued
tool-execution scopes. See [Tool execution](tool-gateway.md).

`GET /api/admin/audit/export` is an administrator browser-session read.
It returns JSON lines, schema version 1, newest first. Each of the
administration and inference sections includes at most `limit` rows
(default 500, maximum 2000). A final `kind` of `export` reports
`truncated` and `limit`. Fields are identifiers, action names, model id,
protocol, status, token counts, latency, a bounded reason code when one
is already stored, and timestamps. The export does not contain prompts,
tool arguments, tool results, or credentials. Personal API tokens and
member sessions are denied. EggUI transcripts and CodeGG sessions stay
in those applications. The same projection is `eggpool audit export`.

`GET /api/user-budget` is available to personal tokens and browser sessions.
Members can read only their own rules and rollups; an active admin may select a
target with `user_id`. The response identifies UTC calendar windows and reports
integer microdollars as modeled/estimated usage, with separate
`provider_reported_microdollars`, `local_estimated_microdollars`, and
`reservation_fallback_microdollars` totals. Unknown usage consumes the
reserved estimate and increments an explicit unknown counter. Each rule carries
an `enforcement` mode: `hard` rules enforce a provable worst-case bound (token
rules require an explicit caller output cap; USD rules require an
operator-configured provider tariff) and deny otherwise, while `estimated`
rules use approximate holds and are never a guaranteed cap. This API does
not represent invoices or exact charges for flat-rate provider accounts.
Requests denied because a hard rule cannot be bounded return HTTP 429 with
machine code `hard_budget_not_enforceable` before any upstream submission.
The response gives corrective guidance for an explicit output cap and, when
applicable, an operator tariff. Exhausted rules use the code
`budget_exceeded`. Profile concurrency and requested-token-rate ceilings also
use HTTP 429 with this code when exceeded. A profile requests-per-minute cap
uses the existing short-window bucket and its `short_window_rate_limited`
response. A requested-token-rate cap without a conservative proof uses the
existing `hard_budget_not_enforceable` refusal. No request or response shape
changed. `remaining` reports, for the target user's own current UTC day and
month rules, each ceiling minus settled usage minus active holds.
A dimension with no ceiling has `remaining: null`. Both member and
administrator responses include `instance_rules`, the configured shared
ceilings. Administrator responses additionally include `instance_usage`.
Members do not receive instance usage or another user's rows, so they cannot
infer who else consumed the shared ceiling.

An optional `[admission_fairness]` policy can add process-local short-window
request throttles before request-body collection. A throttle returns HTTP 429
with `Retry-After`, code `short_window_rate_limited`, and
`X-EggPool-Admission-Scope`; accepted responses expose the remaining allowance
in `X-EggPool-Admission-Remaining` and the window in
`X-EggPool-Admission-Window-Seconds`. These short-window counters reset on
restart and do not replace durable daily/monthly user or instance budgets.

With `[dashboard].enabled = true`, the dashboard also serves browser-session
pages for `/users`, `/profiles`, `/usage`, `/admin/audit`, `/my-account`,
`/my-account/models`, `/my-account/clients`, `/my-account/requests`, and
`/my-account/support`. The client-configuration page renders a ready-to-use
configuration for each supported coding harness, from the origin the instance
declares for its public surface and from the models the signed-in member may
call; it names the environment variable the member's key belongs in and
never a resolved secret. The rendered base URL is that declared origin
normalised to the instance's API root, and a model the member chooses in the
per-target chooser is carried as an encoded query value, so an identifier
that holds a reserved character still resolves to the model it names. The
request log shows the member's own logical requests, newest first, with the
same `X-EggPool-Request-Id` the inference response returned; that response
also carries the compatibility alias `X-Proxy-Request-Id`, and both names
carry the same identifier. The support page states the operator's stored
contact,
the intake paths this instance serves, and the instance's own service state.
Under an operator-public deployment profile these pages render in the public
member surface; a closed instance keeps the console and mounts no support
route. Mutations use same-origin, CSRF-protected form posts
under `/admin/users/*`, `/admin/profiles/*`, `/admin/budget/instance*`, and
`/account/tokens*`.
Billing under `public-paid`: `GET /admin/billing` is the tariff table with its
revision, the recent settlements bounded to 200 with state, attempts, and last
outcome, and the pending, delivered, failed, and unbillable counts.
`POST /admin/billing/tariff` writes one tariff revision and one
`billing_tariff_update` audit row naming the revision;
`POST /admin/billing/settlements/{settlement_id}/retry` reopens one failed record with a
fresh delivery cycle, keeps the original settlement id and body, and writes one
`billing_settlement_retry` audit row. `eggpool settlements export` projects the
records themselves. Neither the endpoint URL path nor the bearer secret appears
in any page, export, log, or diagnostic.

With `[billing].allowance_accounting = true` the same page also shows both
ledger balances per account, a reconciliation view that reports drift and
repairs nothing, a payment-boundary summary, and the pending and failed top-up
rows. `POST /admin/billing/grant` opens one plan period and writes one
`billing_plan_grant` audit row; `POST /admin/billing/adjustment` posts one
bounded audited credit or debit and answers `409` instead of taking a bucket
below zero; `POST /admin/billing/topup/reenable` clears one top-up failure and
requires current consent. The member billing panel on `/my-account` posts to
`/account/billing/overflow`, `/account/billing/spend-order`,
`/account/billing/topup`, `/account/billing/plan`, `/account/billing/consent`,
and `/account/billing/auto-topup`; every one takes
the account from the session and never from a form field. The panel and all six
writes require an active member session; an administrator keeps
`/admin/billing` and sees no member billing panel on `/my-account`.

`POST /payments/credit` is the operator's machine route and is not part of the
browser surface: it is mounted only when `[payments]` carries a grant
credential, authenticates that credential itself in constant time, accepts at
most 4 KiB with unknown fields denied, and answers `200` with
`{"status":"applied"}` or `{"status":"replayed"}`, `400` for a malformed or
out-of-bounds confirmation, `401` for a missing or wrong credential (recorded
as one `payment_grant_rejected` security event), and `409` when a reference was
already credited for a different amount. A refusal body names a category and
never echoes a field. The signed checkout redirect that leads to it is
documented in [the payment boundary](payment-boundary.md).

Administrator pages and writes require an active admin browser session;
members can read only their own usage, model access, and credentials. Agent
tokens never authenticate these pages. A newly issued token is returned once
in a `no-store` response and omitted from the account page thereafter.
Profile edits use a version check so a stale form cannot overwrite a newer
edit. The audit view contains actor, action, target type, target ID, and time;
it does not record passwords, token values, prompts, or request bodies. Its
administrator-only `Security events` section shows up to 200 newest-first
minute aggregates with event code, outcome, principal kind, count, and a
username resolved for display (or `-` when unavailable). Event rows do not
store usernames, credentials, raw IP addresses, request paths, prompts, or
bodies; this section is separate from and does not change the gateway audit
export.
