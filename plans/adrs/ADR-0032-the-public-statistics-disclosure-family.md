# ADR-0032: The public statistics disclosure family

Status: accepted

Date: 2026-12-09

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (the disclosure boundary; **decisions 5 and 6 are qualified by this record**
  - decisions 1 to 4 and 7 to 10 stay in force)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (**decisions 2 and 8 are qualified by this record** - decisions 1, 3 to 7
  stay in force)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md`
  (**decision 7 is qualified by this record** - decisions 1 to 6 stay in force)

## Context

The public statistics page publishes a request-backed day and rollup-backed week and month, with fixed windows, defined traffic and quality measures, and per-model figures. ADR-0017 established a separate public projection and a
boundary that excludes operator supply and margin facts. ADR-0024 fixed the
request-backed and rollup-backed windows, and ADR-0029 kept a family of
reference-page figures deferred until their sources and disclosure rules were
settled.

The six blocked public-deployment plans M036 through M041 require one shared
record before implementation. Their questions are not one query-design
problem: they concern member-derived facts, provider naming, authorship,
commercial data, geolocation, and third-party evaluations. This record makes
a separate disclosure decision for each fact and does not make the public
projection a general-purpose view of operational data.

The existing schema explains why each fact needs its own boundary. Migration
`0057_request_attribution.sql` adds nullable `requests.user_id`, and the
publication path falls back to a legacy shared-key principal whose user id is
NULL. A distinct-member count can therefore exclude shared-key traffic, but a
member-derived count is not an aggregate-store figure.

Migration `0019_client_ip.sql` adds nullable `requests.client_ip`, but the
production request insert in `rust/src/db/hot_statements.rs` does not bind
that column. The address field has no production writer today.

Migration `0032_usage_rollups.sql` keys `usage_rollups` by
`(bucket_start, bucket_size_s, provider_id, model_id, account_id, protocol, streamed, status)`.
The table carries request, error, token, cache, latency, first-byte, byte, and
cost counters, but carries no member key. The public week and month projections
sum provider and account dimensions away.

Migration `0059_user_budgets.sql` defines `user_budget_usage` by member,
model, and window, with `cost_microdollars` among its values. That store does
not define a session, and a per-member cost remains an operator's commercial
fact rather than a public traffic measure.

Migration `0036_model_info.sql` defines `model_info_canonical.detail_json`.
The stored JSON includes a `benchmarks` array that the console model view
already renders from cached model metadata. Migration
`0038_model_info_phase5.sql` defines the per-model
`model_info_overrides.hide_benchmark_sources` flag.

The public projection guard in `rust/src/public_stats.rs` currently rejects
provider, account, cost, byte, error, and request-identity columns. The public
HTML remains server-rendered and script-free, and it uses its own restrictive
content security policy in `rust/src/server/dashboard/response.rs`.

These facts permit some aggregates without changing the existing windows, but
they do not make every available field safe to publish. The reference guide's
figures are not a disclosure policy, and no new panel may infer identities,
authorship, costs, or measurements from a field whose meaning is different.

## Decision drivers

- Each public figure must have a bounded, stated source and a definition that distinguishes it from the instance's other facts.
- A reader must not be able to identify a member, account, credential, or upstream from a public row.
- The public page keeps its fixed windows, its unauthenticated read boundary, its response policy, and its script-free implementation.
- A new dimension is admitted only to the query whose decision needs it.
- New facts do not introduce caller-controlled windows or public-read network dependencies.
- The operator remains the authority for local model-to-author knowledge.
- A commercial figure with no safe session meaning remains unpublished rather than acquiring a convenient but unsupported definition.

## Considered options

### Option A - Keep the entire family deferred

Leave all six plans blocked and publish none of the figures.

Benefits: the current public projection and its disclosure boundary do not
change, and no new query, configuration, write-path data, or metadata panel is
needed.

Costs: it declines figures whose sources already exist or can be bounded, and
it leaves the registered milestones without the maintainer-directed shared
decision they require.

### Option B - Publish every reference-guide figure from available fields

Add a panel for each figure and select whichever existing columns appear to
supply it.

Rejected: an available cost column is not a session definition, a model id is
not an author, and a cached benchmark is not a measurement of this instance.
A provider row can also name a small upstream, while an address-based panel
would require a trusted ingress rule and a country derivation that do not exist
today.

### Option C - Decide each figure at its own disclosure boundary

Publish only the explicitly bounded member, provider, author, geography, and
benchmark projections, and refuse cost per session.

Benefits: each newly published fact has a source, a denominator or attribution
rule, and a stated limitation. The existing projections remain constrained,
and the cost refusal does not require a session table or a rounding policy.

Costs: the member figures and geography need bounded request-path work, the
provider share creates one narrow exception to the current provider-column
guard, the author map needs operator configuration, and the new panels make
the public disclosure surface broader.

Option C is selected.

## Decision

1. **Unique members (M036).** A distinct-member count may be published for the
   request-backed *Last 24 hours* window as `COUNT(DISTINCT user_id)` over
   that window. NULL user ids, which shared-key traffic carries, are excluded,
   and the page states that exclusion. If fewer than five distinct members
   occur in the window, the count is withheld rather than shown as zero or as a
   smaller number. The page says that it was withheld because the window's
   traffic was too small to publish a number about people without identifying
   them. No member id, email, credential, or per-member row reaches the page.

2. **Weekly retention (M036).** The figure uses the fixed trailing 30-day
   request-backed window, with its first seven days as the cohort period. The
   cohort is the members whose first request in that window falls in those
   first seven days, anchored on `requests.started_at` for each member's first
   request. A cohort member is retained when that member makes at least one
   further request inside the same 30-day window. The figure is the percentage
   of the cohort that returned, and the page states both the cohort size and
   the window. A cohort smaller than five members is withheld with the same
   reason used for the distinct-member count.

3. **Provider share (M037).** A provider may be named only in a share of the
   week and month windows' requests, computed from the aggregate store those
   windows already read and grouped by `provider_id`. The share is a
   percentage of the window's requests. The panel has no model-level provider
   breakdown and publishes no account-level fact. A provider below one percent
   of the window's requests is aggregated into one *Other providers* row;
   exactly one percent may be named. `provider_id` is permitted in this
   provider-share query alone and remains forbidden in every other public
   query.

4. **Model author share (M038).** The model-to-author mapping is
   operator-configured in a new `[public_stats].model_authors` map from model
   id to author name. The map is applied in the projection and is not written
   into the model catalogue or another store, so correcting a mapping reshapes
   published figures without a migration. A model without a mapping contributes
   to one published *Unmapped models* row and is never assigned an author by
   inference. The page states that the mapping is operator-set. Author share
   is the mapped models' share of the same window's requests, with unmapped
   traffic remaining in the unmapped row.

5. **Cost per session (M039).** No cost-per-session figure is published. The
   instance's cost columns are operator commercial facts, while this public
   surface publishes traffic and quality figures. This item is closed by
   refusing the figure rather than by defining a session unit or a rounding
   rule. A session boundary, currency, unit, and suppression rule are
   deliberately not decided because nothing is published. The reference
   guide's session-cost figure is not reproduced.

6. **Geography (M040).** Geography is published at country granularity only.
   The request's peer address is resolved through a bundled, repository-owned
   country-level address-to-country asset at the write path. No address is
   stored, and the public read path makes no network call. The ingress change
   resolves the peer address under the same trust rule as
   `rust/src/server/auth.rs::throttle_peer_ip`: a forwarded address is
   believed only when the socket peer is configured in
   `security.trusted_proxies`; otherwise the socket address is used. The
   write path stores the resulting country code, not the raw address. A
   country with fewer than five requests in the window is aggregated into one
   *Other countries* row.

7. **Benchmark scores (M041).** A third party's score may be published from
   the instance's cached `model_info_canonical.detail_json` `benchmarks`
   array. The public read path never fetches a score. Every published score
   names the party that produced it and states the age of the observation. A
   score appears in its own panel, never inside the window's traffic figures,
   and the page says that it is a third party's evaluation rather than a
   measurement of this instance's traffic. A model whose operator hid its
   benchmark sources with `model_info_overrides.hide_benchmark_sources`
   publishes no score. A model with no metadata publishes the empty state,
   not a placeholder.

## Consequences

### Positive

- Three figures from the deferred family are published: unique members, weekly
  retention, and provider share.
- Author share is published with an operator-set model mapping, and unmapped
  traffic stays visibly unmapped.
- Geography is published with a bundled country-level asset rather than a raw address or a public-read network lookup.
- Benchmark scores are published from cached third-party metadata with
  attribution and age, separate from this instance's traffic measurements.
- Cost per session is refused without creating a session definition that the
  request log does not support.
- The existing fixed-window and script-free contracts remain in force.

### Negative

- Member-derived figures make a public statement about people, so the five-
  member rule and its explicit withheld explanation are part of the contract.
- Retention reads request rows across a fixed 30-day window and adds work to a
  cache refresh; M036 must demonstrate that the bounded projection fits the
  existing public read budget.
- Provider share names some upstreams and therefore requires a narrow,
  testable exception to the existing provider-column prohibition.
- The author map is operator-maintained and can be incomplete or stale against
  the model catalogue.
- Geography adds a code-owned asset and a country-code write to request
  publication; the asset's source and redistribution terms must be verified
  before it is bundled.
- Benchmark metadata can age between refreshes, so its observation age must
  remain visible and a missing value must not be rendered as a score.

### Neutral or deferred

- Three deferred figures are published, one with an operator-set mapping, one
  with a bundled asset, and one from cached third-party metadata.
- Cost per session remains refused; its unit, currency, session boundary, and
  suppression rule remain undecided.
- The public page still has no caller-selected window, query parameter, or
  browser-side program.
- Raw addresses remain absent from request storage, so no address-retention
  period is introduced by this decision.

## Compatibility and migration

The distinct-member query uses the nullable member key migration 0057 already
added. It adds no member-keyed aggregate and no member rows to a public result.
The retention query also uses request rows and the fixed 30-day window; it
introduces no signup-cohort table or per-member public output.

Provider share uses the existing rollup key and counters. Its query is a new
projection, but it does not change the week or month totals or their existing
provider-free rows.

The author map adds the typed `[public_stats].model_authors` configuration
value. An absent mapping leaves models unmapped, and no database migration is
needed.

Geography requires a derived country-code value in request storage and an
append-only schema change for that value. The write path stores no raw peer
address, and old rows are not backfilled from addresses because none have been
recorded by the production writer.

Benchmark scores use the canonical model metadata already stored by the
instance, so no public-read network dependency or metadata fetch is added. The
cost-per-session refusal changes no cost storage and adds no session table.

The page's existing totals, windows, models, cache, read budget, and response
policy remain unchanged except for the new figures and their dedicated bounded
projections.

## Security and reliability implications

- The member count and retention result expose aggregates only. NULL shared-key
  traffic is excluded from the distinct count, and either member figure below
  its five-member threshold is withheld with the stated privacy reason.
- The retention query uses only the fixed 30-day window and its first seven
  days as the cohort period. It accepts no visitor-supplied period or identity.
- The provider query selects `provider_id` only for the share projection.
  Every other public query continues to reject provider, account, cost, byte,
  error, and request-identity columns.
- The author mapping is operator input, not an inference from a model id, a
  provider, or a catalogue family. A missing map entry remains unmapped.
- The geography write path trusts forwarded address data only from a configured
  trusted proxy. The raw address is neither persisted nor published, and the
  public read path uses the stored country code without making a network call.
- The bundled geolocation asset must remain repository-owned and its
  redistribution terms must be verified before inclusion.
- A benchmark score stays attributed to its third-party source and observation
  time. It cannot change routing, admission, pricing, or the instance's own
  traffic totals.
- The cost columns remain outside the public projection, and the public page
  remains server-rendered, script-free, and under its own content security
  policy.

## Verification

- A member-count test proves that NULL user ids are excluded, the count is
  withheld below five, and the number and its shared-key exclusion are labelled
  at five and above.
- A retention test proves the first-request cohort uses the first seven days
  of the fixed 30-day window, counts a later request only inside that same
  window, and withholds cohorts smaller than five.
- A provider-share test proves requests are the denominator, providers below
  one percent join *Other providers*, exactly one percent may be named, and no
  model or account dimension reaches the result.
- A query guard permits `provider_id` only in the provider-share query and
  continues to reject it from every other public query.
- An author-share test proves the configured map controls attribution, an
  absent entry reaches *Unmapped models*, and the public page states that the
  mapping is operator-set.
- A cost guard proves no cost-per-session value or cost column reaches the
  public projection or markup.
- A geography test proves trusted-proxy forwarding follows
  `throttle_peer_ip`, untrusted forwarding uses the socket peer, only a
  country code is stored, small countries join *Other countries*, and public
  reads make no network call.
- A benchmark test proves the panel reads cached metadata, attributes each
  score, states its observation age, honours the per-model hide flag, renders
  the empty state without metadata, and is separate from traffic figures.
- The public response retains its script-free markup and existing content
  security policy, and the existing fixed-window projections remain unchanged.

## Supersession

This record supersedes none and rewrites none of the decisions it qualifies.
It qualifies ADR-0017 decisions 5 and 6 by admitting the stated member and
geography-derived facts while retaining fixed windows and the separate public
projection. It qualifies ADR-0024 decisions 2 and 8 by allowing
`provider_id` in the provider-share query alone and by keeping every figure
within a fixed, parameter-free window. It qualifies ADR-0029 decision 7 by
resolving the deferred figures individually and refusing cost per session.
Every other decision in those records remains in force.
