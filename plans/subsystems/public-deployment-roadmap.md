# Public Deployment Roadmap

Status: active

Long-term references:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/000-long-term-specification.md#5-performance-posture`
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Related ADRs:

- Accepted: `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`
  (the billing settlement boundary). Email delivery needs no decision record: it
  is standard SMTP over operator configuration, and verification is optional
  (see M006). M011 to M013 add no decision record as scoped; each plan carries a
  stop condition that names the review finding which would require one.
- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md`
  (prepaid balance, plan allowance, and the operator payment boundary).
- Accepted: `plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md`
  (member-directed spend order; supersedes ADR-0015 decision 2's fixed order and
  leaves every other decision of that record in force).
- Accepted: `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (console-editable public site content, the public stats disclosure boundary,
  the default-hidden plan listing flag, and the signup shell; supersedes
  nothing and leaves M005's nine restart-required leaves in force).
- Accepted: `plans/adrs/ADR-0018-public-front-door-for-operator-public-instances.md`
  (the public front door; supersedes nothing and leaves the profile-blind
  public list unchanged).
- Accepted: `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (the public information experience: a code-owned documentation section, a
  fixed-window statistics series rendered as markup, a visual refresh, and a
  public content security policy; supersedes nothing and does not widen
  ADR-0017's fixed window or its eight-page vocabulary).

## 1. Purpose and ownership boundary

This subsystem owns the operator-visible path from a `local`-profile
installation to an opt-in public deployment: the profile selector and its
fail-closed prerequisites, downstream limit windows that can express
subscription-style periods, plans as durable commercial policy bundles,
per-account redistribution attestation, a public site surface with operator
customization, self-service registration or administrator-issued email
invitations, member rate tiers, free models usable without a balance, and the
metering/settlement boundary that a paid profile charges from.

It consumes, and does not own:

- `rust/src/identity.rs` — human identity, credentials, admin audit, and the
  admin-fenced mutation semantics. A public creation path extends this module's
  authority model; it does not bypass the fence.
- `rust/src/user_budget.rs` and `rust/src/instance_budget.rs` — durable holds,
  settlement, and the intersection rule. New windows extend the existing
  admission and settlement path rather than adding a second one.
- `rust/src/model_policy.rs` — reusable authorization profiles. A plan
  references a profile; it does not redefine one.
- `rust/src/quota/` — upstream provider-account capacity and scoring. This
  subsystem must not read provider quota state to decide a downstream user's
  entitlement, and must not express access denial as provider unhealthiness
  (invariant 12).
- `rust/src/routing/`, `rust/src/wire/`, `rust/src/providers/` — selection,
  codecs, and transport. Untouched.

It must not own: TLS termination or ingress (operator-owned, ADR-0013
decision 6), payment instruments or merchant-of-record duties (decision 4),
multi-organization tenancy or IAM/SSO (§6), or any change to the single SQLite
gate, streaming bridge, or `current_thread` runtime (§5).

## 2. Work classification

### Invariants

- `local` is default; every optional profile is inert unless selected **and**
  fully configured (invariant 13).
- A public profile refuses to start when a declared prerequisite is absent.
  "Starts degraded" is not an outcome.
- An account without a redistribution attestation is ineligible for a public
  profile (invariant 13, ADR-0013 decision 3).
- Charges derive only from an immutable settlement record; estimates,
  telemetry, and dashboard totals are never billable (invariant 14).
- Payment instruments never enter EggPool storage.
- A balance is derived from immutable postings, and a cached bucket value
  equals the sum of its postings.
- A spend order is fixed at admission, so a later toggle, grant, or expiry
  cannot retroactively change what a request was charged against.

### Capabilities

- Operator selects a deployment profile; `local` behavior is unchanged when a
  public profile is off.
- Downstream limits express a session-anchored five-hour period, a weekly
  period with a stable per-account reset, and a monthly period.
- Plans bundle model access and limits, assigned to users.
- A public site renders operator branding and a public entry point separate
  from the admin dashboard.
- Self-service registration with email verification, for operators who enable
  it; or administrator-issued email invitations for an operator who keeps the
  intake closed.
- Member rate tiers: concurrency, requests per minute, and requested tokens per
  second, settable per member class.
- A member-directed spend order: plan first by default, prepaid first for a
  chosen burst, or prepaid disabled entirely, with the rate ceilings following
  whichever source funds the request (ADR-0016).
- Free models usable by a member with no plan and no balance, priced explicitly
  at zero.
- Upstream capacity caps per provider, per provider model, and per account
  (owned jointly with the routing-policy-capacity roadmap).
- Paid access with usage metered and settled through a billing boundary.

### Infrastructure

- Profile resolution inside the runtime generation with fail-closed startup
  validation.
- Schema additions for the new windows and plans (append-only migrations).
- Runtime asset/branding layer replacing compile-time-only assets.
- Settlement ledger and external billing client with idempotent delivery.
- Per-IP abuse controls for unauthenticated surfaces.

### Polish

- Long-lived stream concurrency qualification above the current 16-stream
  envelope.
- Operator documentation for enabling, configuring, and reverting a public
  profile.
- M060: public page read consolidation and fresh conditional responses for
  visitor-independent public HTML.

## 3. Non-goals

- Multi-organization tenancy, organizations/teams nesting, and IAM/SSO.
- An in-process TLS terminator, ACME client, or built-in VPN.
- EggPool acting as merchant of record, computing tax, issuing invoices, or
  storing payment instruments.
- Serving upstream accounts that lack explicit redistribution approval.
- Replacing the single SQLite gate or the `current_thread` runtime, or
  introducing multi-node clustering. Any such change is a separate decision
  under §5.
- Changing any `local`-profile default, including bind address, auth mode,
  dashboard exposure, or the measured envelope.
- A general-purpose CMS. Customization is a bounded branding and content
  surface. Console editing of a fixed page set with bounded plain-text fields is
  inside that boundary (ADR-0017); operator-authored pages are not.

## 4. Current state

Baseline: branch `feat/routing-exposure-provider-family-correction` at
`3ac4f8b8` plus an uncommitted change set (M005/M010) and the ADR-0013
amendment.

This section records the state at that baseline and is not re-audited per
milestone. Where a closed milestone changed a fact, its section below and its
closure record are authoritative; the paragraphs marked after M006 have been
corrected once, because a stale fact here misleads an implementing agent.

**Identity and access (corrected after M006).** Administrator creation is
`create_member*` and the fenced variants in `rust/src/identity.rs`, surfaced as
`POST /admin/users/create` and `eggpool users add`; it sets a temporary password
and forces a change. M006 added the only non-administrator path:
`rust/src/registration.rs` with `create_member_row`, the reserved
`REGISTRATION_ACTOR`, the `pending_registrations` address-to-member record,
selector-and-digest tokens, and a fail-closed per-peer throttle. There is still
no invitation path, so open registration is the invited profile's only intake and
`deployment.rs` refuses to start an invited instance without it. No CAPTCHA,
proof of work, or other human-presence check exists on any surface. Admin
mutations carry a session fence and write admin audit rows; a public path has no
actor to fence on and uses its own reserved authority statement.

**Downstream limits.** `BudgetWindow` (`rust/src/user_budget.rs`) is
`Day | Month`. Migration `0059_user_budgets.sql` enforces
`CHECK (window IN ('day','month'))` on `user_budget_rules`,
`user_budget_usage`, and `user_budget_rule_audit`, and
`user_budget_reservations` carries fixed
`day_start`/`month_start` anchor columns with indexes keyed on them. Changing
a CHECK vocabulary in SQLite requires the table-rebuild pattern; migration
`0068_security_events_legacy_key_rejection.sql` is the in-repo precedent
(create `*_vNN`, copy, drop, rename). Concurrency is already window-spanning
by design. Per-user/concurrency/token/cost dimensions, hard/estimated modes,
and instance-global intersection all exist and are qualified.

**A five-hour/weekly/monthly vocabulary already exists upstream.**
`rust/src/quota/state.rs` defines `QuotaWindowName { FiveHour, Weekly,
Monthly }`, a `QuotaPolicy` carrying capacities and offsets per window ×
{requests, tokens, microdollars}, a rolling `QuotaWindow` fallback
(`18_000` s for five hours), and `PersistedWindowSnapshot` with
`cost_5h`/`cost_7d`/`cost_30d` plus request and token counts.
`rust/src/db/repositories.rs` supplies `UsageWindowSnapshot` from a batched
durable query. Defaults exist (`DEFAULT_REQUEST_CAPACITY_5H = 2_500`,
`_7D = 35_000`, `_30D = 150_000`, `DEFAULT_TOKEN_CAPACITY_5H = 500_000_000`).
Operator `[[accounts]].*_offset_microdollars` are wired into
`QuotaPolicy` offsets in `coordinator/endpoints.rs`, while
`QuotaPolicy.capacity_*` is never assigned from configuration and
`[limits].{five_hour,weekly,monthly}_microdollars` is validated at load and
read by nothing. This is **provider-account** capacity, not downstream
entitlement: it scores accounts for routing. It is the vocabulary and the
durable-window pattern to reuse, not a user-facing limit.

**Plans.** `policy_profiles` (migration `0058_model_policy.sql`) already
carries `default_effect`, `preferred_model_id`, and an unread
`quota_policy_id` column. Budget rules are per-user ad-hoc rows;
`docs/deployment.md` states no budget template is copied. There is no
commercial object, no price, and no assignment that materializes limits.

**Metering.** Usage is durable but advisory: `BudgetEnforcement::Estimated`
is the default, hard USD budgets require an operator tariff, and
`unknown_token_requests`/`unknown_cost_requests` are first-class counters.
The admin page states estimated USD "is not an invoice"
(`rust/src/server/dashboard/render/admin.rs`). Request rows are subject to
retention cleanup.

**Site.** `rust/src/server/dashboard/assets.rs` embeds CSS/JS/favicon with
`include_bytes!`. `[dashboard].theme` selects one of ~51 hardcoded names in
`rust/src/server/dashboard/theme.rs`; `[dashboard].themes_dir` is deprecated
and inert. `/login`, `/account/*`, and the admin dashboard are the only HTML
surfaces; `/` is the admin overview. No unauthenticated public page exists.

**Edge and exposure.** No in-process TLS. `[security].trusted_proxies`
accepts a single `X-Forwarded-Proto: https` from literal peer IPs;
`allow_insecure_web_auth` gates loopback-or-trusted-proxy browser sign-in.
`[server].host` defaults to `0.0.0.0` and there is no profile concept
distinguishing that from a public posture.

**Admission fairness.** `rust/src/request/admission_fairness.rs` is a
process-local 60-second token bucket with optional per-principal and global
rates, configured only in TOML, ephemeral across restart. It is a rate limiter,
not a quota, and not per-plan.

**Measured envelope.** `plans/closure/on-prem-concurrency-performance/002-status.md`
records the only measured matrix: i9-9900K, 16 logical CPUs, NVMe, 1,000
requests per cell. Throughput plateaus at 341 req/s at concurrency 16 (+1.8%
over concurrency 8), and at concurrency 1 the rate is flat at ~42 req/s across
1, 5, 10, 25, and 49 principals. The envelope covers at most 16 concurrent
streams; long-lived stream concurrency above that is unmeasured.

## 5. Target architecture

**Profile resolution.** A `[deployment]` section selects the profile
(`local` default; `public-invited`; `public-paid`). Resolution and
prerequisite validation happen during generation construction, so a bad profile
fails the candidate rather than the first request. The resolved profile is an
immutable field on the runtime generation and is readable by server adapters
without a second config read. Prerequisites are declared per profile and
checked as a set, in the same spirit as `config_reload_policy::classify_transition`
being the single reload authority: one validator, no scattered `if` checks.

**Windows.** `BudgetWindow` gains `FiveHour` (session-anchored) and `Week`
(account-stable reset) alongside `Month`, reusing `QuotaWindowName`'s
vocabulary so the two layers read alike without sharing state. Reservations
carry the anchor they were admitted under, so a request straddling a reset
still occupies the period it started in — the same rule the current
day/month projection already implements. Anchors are computed once per
admission from a single clock read.

**Plans.** A durable `plans` row holds an id, display name, optional price
and interval metadata, a referenced `policy_profiles.id`, and the limit values
for each window. Assignment is a user→plan reference. Assignment materializes
ordinary `user_budget_rules` rows and a policy-profile assignment, so
enforcement stays on the existing path and no second enforcement engine
appears. Changing a plan re-materializes with an audited version bump;
it never rewrites history in place.

**Attestation.** `[[accounts]]` gains an explicit redistribution approval
field. It is operator config, matching §3 ownership (provider topology stays in
TOML). A public profile filters eligible accounts by it at generation build and
fails admission closed if none remains.

**Public surface.** A separate public router namespace serves branding, terms,
pricing, and the entry point to registration or sign-in, gated by the profile.
A runtime asset layer replaces compile-time-only branding: a bounded set of
operator-supplied files (name, logo, palette, legal links, copy) resolved with
content hashing and cache headers, validated at load, and failing closed on a
malformed asset. The admin dashboard keeps its own embedded assets.

**Registration.** A public creation path with email verification, an
unauthenticated per-IP budget, and a bounded pending-registration store.
Verification tokens are single-use and expiring. Creation lands in the existing
users table with an explicit non-admin authority path and its own audit rows.

**Settlement.** A billing boundary module emits immutable settlement records
from completed requests under a paid profile, with idempotent delivery to an
external provider and reconciliation against a stored provider reference.
Nothing in the request hot path waits on the billing provider.

**Ledger and payment boundary.** Balances are EggPool's own double-entry
records: signed integer-microdollar postings into a period-scoped
`plan_allowance` bucket and an unscoped `prepaid` bucket, idempotent by source,
with a cached bucket value that must reconcile to its postings (ADR-0015
decision 1). Admission snapshots the plan/prepaid split with the request so a
toggle changed in flight cannot produce an ambiguous charge (decision 2), and a
plan grant is the operator-set dollar quota, frozen into a period when the
period opens (decision 3). The processor stays outside EggPool, behind three
interfaces - a signed checkout redirect, an authenticated idempotent credit
grant, and a bounded top-up request - and no instrument, cardholder datum, or
processor credential enters the tree (decision 4). Accounting is enabled by
configuration rather than by profile, and it widens exactly one existing gate:
the admission price snapshot (decision 5).

**Scale.** Extend the existing Q008 qualification harness to long-lived stream
concurrency at 64/256/1,024 with realistic provider latency, then let evidence
choose interventions. Cheapest first: allow concurrent readers through the
existing WAL gate, take diagnostics off the hot path by default, batch
publication writes. A multi-thread runtime invalidates the whole measured
envelope and needs its own decision.

## 6. Dependency graph

- M001 → M004 (hard): attestation eligibility requires a resolved profile.
- M001 → M005 (hard): the public surface is profile-gated.
- M001 → M008 (hard): measurement is per-profile.
- M002 → M003 (hard): plan limits need the windows to express them.
- M001 → M006 (hard): registration is a public-profile capability.
- M005 → M006 (hard): registration needs a public entry point.
- M003 → M007 (hard): settlement bills against a plan.
- M003 and M007 → M009 (hard): a ledger grant names a plan product, and a
  ledger debit names a priced completion.
- M009 → M010 (hard): a credit has no destination until the ledger exists.
- M010 → the operator's billing service (interface): ADR-0015 decision 4 fixes
  the three interfaces, so implementation proceeds against a test double while
  closure needs one operator-side run or a recorded substitute.
- M005 → dashboard asset modules (interface): reuses layout/format helpers
  without changing admin rendering.
- M002 → existing budget admission/settlement (interface): stable internal
  contract; no public shape change.
- M006 → email delivery (interface): standard SMTP over operator
  configuration, with no provider hardcoded and no decision record required.
  Verification is optional, so a profile must also work with no outbound mail
  server at all.
- M007 → billing delivery (interface): settlement records are pushed to an
  operator-configured endpoint, so the ADR fixes the endpoint contract,
  authentication, idempotency, reconciliation, and unreachable behaviour
  rather than naming a provider, and qualification needs a reachable endpoint.
- M008 → representative hardware (operational): a claim about a profile needs
  measurements on hardware that can run it.
- M009 → M011 (hard): the free path is a property of the admission split, so the
  split must exist before a zero hold can be expressed.
- M007 → M011 (hard): an explicit zero is a stored fact on a tariff revision,
  not an inference from a missing row.
- M003 → M012 (hard): a plan materializes limits onto the profile a tier rides,
  so the profile reference must exist before a tier can hang from it.
- M001, M005, and M006 → M013 (hard): the profile prerequisite, the public route
  group, and the template intake path.
- M011 and M012 → M013 (soft): neither gates an invitation; together they decide
  what an invited member can use and at what rate.
- M009 → M014 (hard): the split and its reservation record are what the spend
  order is snapshotted into.
- M012 → M014 (hard): the funding-source selection chooses between two ceiling
  sets, so the ceilings must exist first.
- M011 → M014 (soft): a free request holds zero, draws on neither bucket, and
  keeps the member's own ceiling.
- ADR-0016 → M014 (decision, satisfied): the record is accepted and supersedes
  ADR-0015 decision 2's fixed order, so the contract M014 implements is in
  force.
- M031 and M033 → M035 (hard): the published figures and the window control
  that a caller-chosen period replaces are published there, and both are
  closed.
- M031 → M036 to M043 (hard): the published figures and the store they are
  read from; every deferred milestone publishes beside the figures M031
  established.
- ADR-0032 → M036 to M041 (decision, accepted): the record decides each
  fact's boundary in one place, so the family shares it rather than opening
  a second record.
- ADR-0031 → M035 (decision, accepted): the record qualifies ADR-0024
  decision 8, ADR-0028 decision 3, ADR-0030 decision 3, and ADR-0017
  decision 6 for a caller-chosen period.
- ADR-0033 → M042 (decision, accepted): the record qualifies ADR-0025,
  ADR-0024 decision 8, and ADR-0028 decision 2 for a route family and a
  comparison form.
- ADR-0034 → M043 (decision, accepted): the record fixes the buckets, the
  merge rule, and the resolution the published figure claims for the
  distribution the aggregate store now carries.
- ADR-0036 → M047 to M050 (decision, accepted): the record decides the
  declared offering, the published set, the directory, the fact classes, and
  the visitor-selected pair, and it qualifies ADR-0033's leaderboard bound,
  ADR-0024 decision 8, ADR-0028 decision 2, ADR-0029 decision 7, and
  ADR-0017 decision 5 for this work.
- M047 → M048 (hard): a fact sheet is published for a model the offering
  declares, so the declaration must exist first.
- M047 and M048 → M049 (hard): the directory and the pages consume the
  published set and the fact sheet.
- M049 → M050 (hard): the comparison's vocabulary is the published set the
  directory lists.
- M048 → M051 (soft): the fact sheet consumes whatever the store holds, so the
  supply can land before or after it; neither gates the other's closure.
- M041 → M051 (soft): the benchmark store, its projection, and its panel are
  the consumer and the renderer the supply writes for.
- ADR-0042 → M063 (decision, accepted): the shared persistence contract
  requires paired SQLite and PostgreSQL schema changes and one logical schema
  authority.
- public-production M011 → M063 (soft): the payment route's 401 evidence
  exposed the missing security-event vocabulary; the corrective is scoped
  independently and gates no route work.

## 7. Milestones

### Milestone 1 — Deployment profile selection and fail-closed prerequisites

Class: infrastructure

Objective: introduce the profile concept and its validation with zero behavior
change at the default.

Dependencies: none (hard). Interface on `rust/src/config.rs` validation and
`config_reload_policy.rs` classification for the new keys.

Deliverable boundary: a `[deployment]` section, a validated profile enum, a
prerequisite validator that fails generation construction, and the profile
exposed on the runtime generation. Every optional profile is rejected as
unimplemented rather than silently accepted.

User or operator value: an operator can see and select a profile, and cannot
accidentally create a half-configured public instance.

Exit conditions: `local` is default and unchanged; an unimplemented or
prerequisite-incomplete profile fails closed with a typed error; reload
classification is correct for each new key; no route or schema change.

Deferred work: the actual public capabilities.

### Milestone 2 — Downstream limit windows: five-hour session, week, month

Class: capability

Objective: let per-user limits express a session-anchored five-hour period, a
weekly period with a stable reset, and a monthly period.

Dependencies: none (hard). Interface on `user_budget.rs` admission/settlement
and `instance_budget.rs` window projection.

Deliverable boundary: expanded `BudgetWindow`, rebuilt CHECK vocabularies via
append-only migration, reservation anchors for the new windows, correct
window-spanning concurrency, and admin/CLI surfaces able to set them.

User or operator value: an operator can express subscription-shaped periods
without a plan object.

Exit conditions: a request straddling a reset occupies the period it began in;
concurrency still spans windows; day/month behavior is identical for existing
rows; migration is idempotent under interrupt and recovers.

Deferred work: plans and pricing.

### Milestone 3 — Plans as durable commercial policy bundles

Class: capability

Objective: a named plan that bundles model authorization and per-window limits,
assignable to users.

Dependencies: M002 (hard).

Deliverable boundary: `plans` storage, assignment, materialization into
existing budget rules and policy-profile assignment, audited versioning, admin
and CLI surfaces.

User or operator value: assign one bundle instead of hand-building rules per
user.

Exit conditions: assignment is atomic; re-assignment is audited and does not
rewrite history; a user with no plan keeps ad-hoc rules; enforcement uses the
existing path.

Deferred work: pricing, billing, and public display of plans.

### Milestone 4 — Upstream redistribution attestation and profile eligibility

Class: invariant

Objective: make "this upstream may be resold" an explicit per-account operator
attestation that a public profile enforces.

Dependencies: M001 (hard).

Deliverable boundary: an attestation field on `[[accounts]]`, generation-build
filtering for public profiles, and a fail-closed outcome when no attested
account is eligible.

User or operator value: the operator cannot accidentally serve paid traffic
from an unauthorized upstream.

Exit conditions: an unattested account is never selected by a public profile;
`local` selection is unchanged; the refusal is a typed, secret-free diagnostic.

Deferred work: none.

### Milestone 5 — Public site surface and operator customization

Class: capability

Objective: a public-facing page set and a bounded branding surface an operator
can change without rebuilding.

Dependencies: M001 (hard). Interface on the dashboard asset and layout modules.

Deliverable boundary: a public route group separate from the admin dashboard, a
runtime asset layer with validation and cache headers, branding fields (name,
logo, palette, legal links, copy), and a safe fallback to embedded defaults.

User or operator value: the instance can look like the operator's product.

Exit conditions: malformed assets fail closed to defaults with a diagnostic;
no unauthenticated route reaches admin data; `local` serves no new public page.

Deferred work: registration wiring, localisation.

### Milestone 6 — Self-service registration with verification and abuse control

Class: capability

Objective: an operator-enabled public signup that creates a real, non-admin
user after email verification.

Dependencies: M001, M005 (hard). Email delivery (interface): standard SMTP
over operator configuration, with no ADR and no hardcoded provider.

Deliverable boundary: a registration route and flow, a verified-email record,
single-use expiring verification tokens, an unauthenticated per-IP budget, a
bounded pending store, and audit rows. Verification is an admin setting: when
it is off, a registration is active without a delivered link; when it is on,
the user completes registration from an emailed link. Resend and password
recovery reuse the same token machinery, and recovery is a self-service path
that does not loosen the administrator's fenced reset.

User or operator value: users can join without the operator creating each one.

Exit conditions: with verification enabled an unverified account cannot
authenticate; with it disabled a registration is active without a link; token
replay fails for verification, resend, and recovery; a resend respects a
cooldown and does not extend an existing token's life; the abuse budget
throttles rather than silently dropping; the admin path is unchanged; no
credential or token in diagnostics.

Deferred work: paid onboarding.

### Milestone 7 — Billing metering and settlement boundary

Class: capability

Objective: charge metered usage under a paid plan from immutable settlement
records.

Dependencies: M003 (hard). Billing boundary (interface): ADR-0014 is
accepted and fixes the contract. The plan is
`plans/implementation/public-deployment/007-billing-metering-and-settlement-boundary.md`, and it is
`implemented`; its closure record is
`plans/closure/public-deployment/007-status.md`.

Deliverable boundary: a settlement ledger, an idempotent external client,
reconciliation against stored provider references, and a fail-closed rule when
the boundary is unavailable. The operator sets a per-token upstream cost in
the admin settings so a settled request is accounted at the price it was
admitted under, and a model path can be marked explicitly free. The settled
charge is metered from that cost; the plan's price metadata remains a
description of entitlement, never the amount owed. Delivery pushes those
records to an operator-configured endpoint.

User or operator value: usage converts to money without an invoice built from
estimates.

Exit conditions: every charge traces to a settlement record and a plan; the
settled amount is the metered cost at the admission revision and the plan's
price metadata is never the amount owed; a retried delivery does not
double-charge; a request admitted under one cost setting is not repriced by a
later admin edit; an explicitly free path is a stored zero, distinct from a
path with no cost set and from an `unknown_cost_requests` observation;
unavailable billing does not corrupt request success; no payment instrument is
stored.

Deferred work: tax, refunds, proration policy.

### Milestone 8 — Public-profile scale qualification

Class: polish

Objective: measure and bound long-lived stream concurrency per profile.

Dependencies: M001 (hard). Representative hardware (operational).

Deliverable boundary: extended Q008 coverage for open-stream counts above 16
with realistic provider latency, a documented per-profile envelope, and
publishing-admission/concurrency-limit response at the new scale.

User or operator value: an operator knows what a public profile can carry.

Exit conditions: evidence recorded per profile; no claim beyond measurement;
any runtime change is separately decided and re-qualified.

Deferred work: multi-node.

### Milestone 9 — Prepaid allowance ledger and admission debit

Class: capability

Objective: an account can hold a plan allowance and a prepaid balance;
admission refuses an unfunded request, and a completed request is debited
exactly its settled amount against the split fixed when it was admitted.

Dependencies: M003 and M007 (hard).

Deliverable boundary: migration v75 (postings, cached balances, per-account
overflow, plan periods, admission splits, and the plan grant columns), the
admission split with a `402` refusal, finalization postings, period expiry,
operator grant and adjustment surfaces, and a member balance with the overflow
toggle.

Identifier: `plans/implementation/public-deployment/009-prepaid-allowance-ledger-and-admission-debit.md`.

User or operator value: usage is accounted against money that was actually
granted, and an account cannot spend a balance it does not hold.

Exit conditions: a debit realizes exactly the settlement amount across the
snapshotted split; a replay realizes nothing; no bucket goes negative; a cached
balance equals the sum of its postings; with accounting disabled nothing
changes.

Deferred work: everything that touches a payment processor (M010).

### Milestone 10 — Operator payment boundary and auto top-up

Class: capability

Objective: a member raises their balance or opens a plan period through the
operator's billing service, in round dollar amounts, with no instrument
entering EggPool.

Dependencies: M009 (hard). The operator's billing service (interface).

Deliverable boundary: a `[payments]` section with secret handling, a signed
checkout redirect, one authenticated idempotent credit-grant endpoint, auto
top-up on a threshold crossing with disable-on-failure, recorded consent, and
the member and operator surfaces.

Identifier: `plans/implementation/public-deployment/010-operator-payment-boundary-and-auto-top-up.md`.

User or operator value: money can enter the system without the operator's
processor becoming an EggPool dependency.

Exit conditions: a credit applies only on an authenticated confirmation; a
replay changes nothing and a conflicting replay is refused; auto top-up fires
once per crossing and never re-enables itself; no secret is displayed, logged,
stored, or exported; an absent `[payments]` section behaves exactly as today.

Deferred work: tax, invoicing, rail refunds, and the operator's regulatory
posture.

### Milestone 11 — Free-model admission and explicit zero pricing

Class: capability

Objective: a model the operator prices at exactly zero is usable by a member
with no plan allowance and no prepaid balance. The member's rate limit is the
only gate, and the request settles at zero without a posting. Free is an
explicit operator price of zero for one provider and model, never the absence of
a price.

Dependencies: M009 (hard) for the admission split and the `402` refusal; M007
(hard) for the stored free marker on a tariff revision; M012 (soft), because a
free model still obeys the member's tier.

Deliverable boundary: a zero hold whenever the admitted price is explicitly
zero, removal of the balance requirement for that case, a distinct typed outcome
when accounting is enabled and no complete price exists, and an operator surface
that distinguishes priced, free, and unpriced. No schema change, no new price
field, and no change to settlement arithmetic.

Identifier: `plans/implementation/public-deployment/011-free-model-admission.md`.

User or operator value: an operator can host entirely free models, or a free
tier beside paid ones, and a member with nothing to spend can use them.

Exit conditions: a zero-balance member's free-model request admits, completes,
and settles at zero; the same member's priced request still refuses `402`; an
unpriced model under accounting refuses with its own outcome instead of
admitting at zero; the operator can tell the three states apart; no posting is
written at zero.

Deferred work: per-model free allowances, promotional windows, plan pricing, and
any use of the unread `routing.unknown_request_reservation_microdollars` leaf,
which stays a dead leaf until a separate decision gives it an owner.

### Milestone 12 — Member rate tiers

Class: capability

Objective: each member class carries its own concurrency, requests-per-minute,
and requested-tokens-per-second ceilings. The ceilings live on the
authorization profile a plan already references, and the default member profile
is the no-plan fallback, so a prepaid consumer can carry a generous tier while a
low-priced plan carries a tight concurrency ceiling.

Dependencies: M003 (hard, closed), because assignment materializes plan limits
onto a referenced profile; M011 (soft); interface on
`ModelPolicyService::snapshot` and the process-local fairness bucket.

Deliverable boundary: three nullable ceilings on `policy_profiles` by append-only
migration, snapshot projection with default-profile fallback, intersection with
the existing user, instance, and fairness ceilings, the minute rate in the
existing bucket, the token rate in one new process-local bucket, admin and CLI
rendering, and documentation of the restart reset. No per-model downstream tier
and no durable rate counter.

Identifier: `plans/implementation/public-deployment/012-member-rate-tiers.md`.

User or operator value: an operator sets a per-class posture instead of editing
rules per user, and the tightest applicable ceiling always wins.

Exit conditions: two members on different profiles observe different ceilings
under one load; the smallest applicable ceiling wins and no ceiling widens
another; a refusal creates no request row, consumes no attempt, and leaves
account health untouched; with every ceiling unset the instance behaves exactly
as the baseline; the four-value window vocabulary is unchanged.

Deferred work: per-model downstream tiers, durable rate counters, priority
classes, and the funding-source selection that Milestone 14 adds under
ADR-0016.

### Milestone 13 — Invitation provisioning

Class: capability

Objective: an operator can invite one person by email to become a member, and
that person can accept once from a link, without open registration being
enabled. The invitation is single-use, expiring, revocable, address bound, and
stored as a selector and a digest; issuing and revoking it require an active
administrator and write an audit row.

Dependencies: M001, M005, and M006 (hard). The invited profile's prerequisite
must accept an intake path rather than registration specifically, the public
route group must exist, and the token, throttle, and creation machinery must be
reusable.

Deliverable boundary: an additive invitation store; a
`[registration].invitations_enabled` setting; the prerequisite correction from
registration to an intake path, with the mail requirement named when invitations
are on; administrator issue, list, and revoke surfaces; one public acceptance
path behind the sessionless CSRF cookie and the per-peer throttle; synchronous
delivery with a compensating delete; and member creation through the existing
non-administrator path. No CLI command, no resend, no bulk invitation, and no
change to administrator creation.

Identifier: `plans/implementation/public-deployment/013-invitation-provisioning.md`.

User or operator value: a small team on a public instance that is not on the
operator's LAN gets accounts without open registration and without payment, and
the operator no longer has to distribute temporary passwords.

Exit conditions: an instance starts with registration off and invitations on and
serves only the invitation path; an issued invitation exists in storage only as
a selector and a digest and is delivered as one link; acceptance creates exactly
one member who can sign in, holds the configured or default profile, and appears
under the reserved audit actor; replay, expiry, revocation, and an unknown token
all render one indistinguishable refusal; an undelivered invitation leaves no
row and reports a typed failure; `local` and every instance with invitations off
behave exactly as the baseline.

Deferred work: CLI parity, resend, bulk or domain invitations, retention of
expired rows, invitation-scoped onboarding pages, and any human-presence check.

### Milestone 14 — Funding-source rate tiers and member-directed spend order

Class: capability

Objective: the ceiling a request runs under follows the source that funds it. A
member holding both a plan allowance and a prepaid balance draws the plan first
by default and runs at the plan's tighter ceiling; when the plan is exhausted,
later requests draw prepaid at the higher ceiling. The member can invert the
order deliberately, for a bounded burst, to buy that higher ceiling at the
higher price.

Dependencies: M009 (hard) and M012 (hard) - the selection chooses between two
ceiling sets, so the ceilings must exist first. ADR-0016 is accepted, so the
spend-order contract is settled. M011 is soft.

Deliverable boundary: a three-state member preference with an optional absolute
expiry and a recorded acknowledgement; a stored order in the admission split;
the prepaid-first allocation and its settlement symmetry; two ceiling sets in
the policy snapshot - the plan's profile and a designated prepaid profile that
falls back to the member's own - with a resolver that keeps model authorization
out of the choice; a predicted source for the two process-local rate buckets while the
concurrency and money decisions stay exact; one shared concurrency pool; the
member control with the price warning and duration presets; read-only
administrator visibility; and the legacy overflow route mapped onto the new
states. No second concurrency pool, no prepaid entitlement beyond the plan, no
administrative write, and no scheduled expiry.

Identifier: `plans/implementation/public-deployment/014-funding-source-rate-tiers.md`.

User or operator value: a member buys concurrency for a short burst without a
second account or a second billing relationship, and the default order stays
the cheapest source.

Exit conditions: a default member draws plan first and runs at the plan ceiling,
then draws prepaid at the higher ceiling once the plan is exhausted; an
inverted order takes effect only after the acknowledgement and carries its
expiry; the default returns by itself when the expiry passes, with no task; a
member who disables prepaid is refused with `402` while their balance is
positive; the split names the order in force and the settlement posts exactly
that order; and with no preference stored the instance behaves exactly as the
baseline.

Deferred work: per-source durable counters, a per-plan prepaid discount,
prepaid access to models outside the plan's entitlement, an administrative
override of a member's order, and any automatic selection by time, depth, or
health.

### Milestone 15 — Console-editable public site, public stats, and signup continuity

Class: capability

Objective: an operator running a public instance edits the site's pages,
branding, stats switch, and public plan listing from the console with no
restart; a visitor reads totals and per-model latency without learning a
provider, an account, or a cost; and signup renders the same product as the
site it belongs to.

Dependencies: M003 (hard), M005 (hard), and M006 (hard) - the plan row, the
public site surface, and the registration surface are the three things this
milestone extends. ADR-0017 is accepted, so the content store, the fixed page
vocabulary, the disclosure boundary, and the default-off switch are settled.
M011 and M013 are soft.

Deliverable boundary: a stored content override that wins over the configured
baseline with no new configuration leaf; a fixed page set with bounded
plain-text fields; branding overrides carrying the configuration's own bounds
and grammars; a separate public stats projection over a fixed window that
selects no provider, account, cost, byte, error-text, or request-identity
column, cached in a process-local single slot with a single-flight refresh and
fronted by a per-IP read budget that denies at capacity; a stats switch that
defaults off; an additive default-hidden plan listing flag with an
operator-supplied currency label; seven new public pages and one embedded
stylesheet; the signup pages moved onto the public shell with every registration
gate unchanged; and a console editor whose writes are CSRF-checked,
administrator-fenced, audited, and redirecting. No operator-authored pages, no
markdown, no caller-selected period, no CLI command, and no HTTP-triggered
generation rebuild.

Identifier: `plans/implementation/public-deployment/015-console-editable-public-site-and-public-stats.md`.

User or operator value: an operator runs their public site without editing a
configuration file or restarting a process, and a visitor sees what the service
does, what it costs, and how to sign up in one coherent product.

Exit conditions: an administrator changes a page title, a page body, the brand
name, the stats switch, and a plan's listing from the console and each change is
visible on the next public request with no restart; with the switch off no
statistics render and no stats query runs; with it on the page shows totals and
per-model names and latency and no provider, account, cost, or request identity;
an unlisted plan never appears publicly; every public page is unauthenticated
under an operator-public profile and 404 under `local`; every signup page
renders the public shell and every registration gate still refuses what it
refused before; and every console write is CSRF-checked, administrator-fenced,
audited, and redirecting.

Deferred work: operator-authored or operator-deletable pages, markdown and raw
HTML, additional image slots, a caller-selected stats period and historical
charts, any per-provider or per-account public figure, a CLI command for site
content, and an HTTP-triggered generation rebuild.

### Milestone 16 — The public front door of an operator-public instance

Class: capability

Objective: an operator running a public instance can open the instance root in
a browser and see the public site with no sign-in, while the dashboard console
stays at the same path for a signed-in operator session; a closed instance is
unchanged.

Dependencies: M005 (hard) - the public site surface is what the front door
serves. ADR-0018 is accepted, so the front-door rule, the profile-aware gate,
the member treatment, and the no-configuration decision are settled. M015 is
soft: the front door renders the landing page the stored content backs.

Deliverable boundary: one profile-aware path predicate in the authentication
middleware; one front-door handler that renders the public landing page for a
visitor and the dashboard overview for an operator session; a router that mounts
the apex exactly once on mutually exclusive branches; a member treated as a
visitor at the apex and refused everywhere else; a rejected session served the
public page; three HTTP-level tests and one tooling guard. No second public
URL, no console relocation, no operator switch, no configuration leaf, and no
migration.

Identifier: `plans/implementation/public-deployment/016-public-front-door-for-operator-public-instances.md`.

User or operator value: a public instance can be inspected the way a visitor
sees it, and the operator does not have to learn a second URL for the console.

Exit conditions: an anonymous visitor at the instance root receives the public
landing page under an operator-public profile with no sign-in handoff and no
cookie; a signed-in operator session at the same path receives the dashboard
overview with its query parameters; a member session receives the public page
there and is still refused every console page; a rejected session receives the
public page there and is still refused every console page; a closed instance
still answers the anonymous root with the sign-in handoff, mounts no public
path, and serves the console to an operator session; and the apex is absent
from the profile-blind public list and mounted exactly once.

Deferred work: a second public URL, a console at another path, an operator
switch for the front door alone, and a lenient query parser for the apex.

### Milestone 17 — The public information experience

Class: capability

Objective: a visitor to an operator-public instance can learn how to call it
from a documentation section the runtime ships, can read the shape of the
trailing 24 hours as a chart that states its own freshness, and finds the
public site reading as a product surface rather than a default page.

Dependencies: M005 (hard) - the public site surface is what the documentation
section and the refreshed stylesheet extend. ADR-0019 is accepted, so the
code-owned documentation boundary, the fixed-window series, the markup-only
chart, the exact-path rule, and the no-configuration decision are settled.
M015 and M016 are soft: this milestone builds on their surfaces, and neither
blocks nor is blocked by it.

Deliverable boundary: a code-owned documentation module compiled into the
binary over a fixed six-topic vocabulary; seven exact public paths for the
index and the topics; one additional hourly aggregate over the same fixed
24-hour window the statistics page already scans, rendered as a
server-generated inline SVG chart with a summary sentence and a freshness
line; a token-driven public stylesheet with a hero, a card grid, a
documentation sidebar, refreshed metric and table presentation, and a footer;
a public-only content security policy that forbids script by default; and
Rust HTTP tests and tooling guards. No operator-editable documentation, no
caller-selected period, no historical chart, no stored state, no
configuration leaf, and no migration.

Identifier: `plans/implementation/public-deployment/017-public-information-experience.md`.

User or operator value: a visitor can use the instance without an operator,
and an operator's public site reads as a product rather than as a default
page, without editing a file, restarting a process, or storing anything.

Exit conditions: an anonymous visitor at `/site/docs` receives the index
listing exactly the six topics, and an anonymous visitor at each topic path
receives that topic with its sections, lists, code blocks, and fact tables; a
closed profile serves none of the documentation paths and mounts no public
route; the statistics page renders a summary sentence, a freshness line
naming the window and the generation time, an SVG chart with one column per
hour in the window, and the per-model table; the series aggregate uses the
same fixed 24-hour window, accepts no caller-supplied parameter, and selects
no forbidden column; no public page contains a script element or an external
resource reference, and the public response policy forbids script by default;
the stored page vocabulary remains exactly eight slugs; and a `local`
instance is behaviourally identical to the baseline.

Deferred work: operator-editable documentation, a caller-selected statistics
period and any historical chart, a public model catalogue, a public health
indicator, a public status feed, and any restyling of the console.

### Milestone 18 — The public surface adopts the console theme

Class: capability

Objective: a visitor to an operator-public instance sees a public site that
looks like the console the operator themes, and every public page in every
bundled theme is readable: the theme's tokens are the source, the public
palette is derived from them against a readability floor per role, and the
operating system's colour preference is no longer a palette source.

Dependencies: M005 (hard) - the public site surface is what the theme
projection lands on. M017 (hard) - the public stylesheet, the registration
surface, and the statistics chart are the surfaces this milestone restyles,
and M017 is closed. ADR-0020 is accepted, so the shared theme module, the
derived palette, the branding-colour precedence, the unthemed series
palette, and the no-configuration decision are settled. M015 and M016 are
soft.

Deliverable boundary: the theme system moves from a console-private module
to a shared crate-level module; a derived public palette with one
readability floor per role; the public stylesheet retires its
`prefers-color-scheme` block and takes its palette from the theme; the
operator's branding colour wins and is readability-checked the same way; the
console's generic form controls are themed; the chart's axis text meets the
12-pixel floor; and Rust unit and HTTP tests and tooling guards. No public
theme picker, no visitor-facing light or dark toggle, no themed chart
series, no second configuration leaf, no migration, and no stored state.

Identifier: `plans/implementation/public-deployment/018-public-surface-adopts-the-console-theme.md`.

User or operator value: one theme leaf gives the operator a single visual
identity across the console and the public site, and every public page in
every bundled theme is readable rather than merely decorated.

Exit conditions: a public page served under an operator-public profile
carries the selected theme's palette and the operating system's colour
preference is no longer consulted; every bundled theme's public palette
clears 4.5:1 for text, muted text, and the accent against the page, the
card, and the tinted surface, and 3:1 for the control boundary against the
page; an operator's configured branding colour is used in preference to the
theme's and is moved only when it would otherwise ship unreadable; an unset
branding colour inherits the theme's and the console editor names the
colour the page renders; the console's generic form controls are themed and
the site editor shows no native white input; no public page contains a
script element or an external resource reference; and a `local` instance is
behaviourally identical to the baseline.

Deferred work: a public theme picker, a visitor-facing light or dark
toggle, per-page theming, a themed chart series palette, and any restyling
of the console's layout.

### Milestone 19 — The operator-settable public appearance and the developer-grade public site

Class: capability

Objective: an operator controls the public site's appearance live from the
console — a theme name and one colour per palette role, every one of them
readability-checked the same way the theme's own colours are — and a visitor
to an operator-public instance lands on a public site that reads as a product
a developer would choose: a hero, a terminal, the request path, and a
statement of what the instance publishes and what it never publishes.

Dependencies: M005 (hard) - the public site surface is what the appearance
lands on. M017 (hard) - the public stylesheet, the documentation section, and
the statistics chart are the surfaces this milestone restyles, and M017 is
closed. M018 (hard) - the shared theme module and the derived palette are the
substrate the appearance is projected onto, and M018 is closed. ADR-0021 is
accepted, so the stored appearance, the derivation order, the design system,
and the motion guard are settled. M015 and M016 are soft.

Deliverable boundary: one additive migration that gives the public site
singleton a theme column and one colour column per palette role; the stored
state, its validation, its read, and its write; a palette projection whose
role seeds are the operator's stored overrides; the console site editor's
theme picker and colour fields; a code-owned pixel design system with
stepped, reduced-motion-safe CSS motion; and a landing page rebuilt as a
hero, a terminal panel, a technical ticker, a request-path pipeline, a
transparency section, and a documentation grid. No configuration leaf, no
second appearance store, no public route, no stored page, no script, no
third-party asset, and no change to the statistics window, the projection, or
the read budget.

Identifier: `plans/implementation/public-deployment/019-operator-settable-public-appearance-and-developer-grade-public-site.md`.

User or operator value: the operator sets the public site's look from the
console and sees it on the next request, and a developer visiting the site
learns the endpoint, the request path, and the operator's disclosure
boundary without reading anything else.

Exit conditions: a stored theme name wins over the console's theme and an
absent one inherits it; an unknown theme name is refused on write and
normalised on read; a stored colour that would ship unreadable is moved and
one that already clears its floor is rendered as chosen; the editor's
inherited-baseline hint names the colour the page renders; every public page
renders the design system in a dark theme and in a light theme; every
animation is CSS-only and disabled under a reduced-motion preference; no
public page contains a script element or a third-party asset; the landing
page reads no statistics; and a `local` instance is behaviourally identical
to the baseline.

Deferred work: a visitor-facing theme toggle, per-page theming, live figures
on the landing page, an operator-editable transparency statement, a public
model catalogue, a public status feed, and any restyling of the console's
layout.

### Milestone 20 — The code-owned public palette, type system, and reading rhythm

Class: capability

Objective: the public site stops inheriting a palette that was designed for a
dense console. An instance nobody edited renders a designed public face - a
graphite canvas, one neutral ink, one rule, one accent - and a visitor reads a
surface that states the wire contract, the request path, and the disclosure
boundary in the order a developer looks for them.

Dependencies: M019 (hard) - the stored appearance, the palette projection, and
the pixel design system are the substrate this milestone corrects, and M019 is
closed. ADR-0022 is accepted, so the three stored theme states, the neutral
chroma cap, the type split, the three elevation tiers, and the accessibility
floor are settled. M017 is soft, for the documentation and statistics surfaces
this milestone restyles. M015 and M016 are soft.

Deliverable boundary: a code-owned default palette in `rust/src/theme.rs`
with its three-state theme resolution and the 12% neutral cap for
theme-projected colours; the palette derivation seeding the control boundary
from its own designed value instead of re-lifting the hairline; a stylesheet
rebuilt around a type split by role, three elevation tiers, a band rhythm, one
scrolling navigation row, a focus ring, a skip link, and 44px targets; a
landing page rebuilt around a raised hero and a request example, a
specification strip, and alternating section bands; a footer and navigation
reorganised so the legal links leave the header; and the registration shell
carrying the same skip link and main landmark. No migration, no configuration
leaf, no second appearance store, no public route, no stored page, no script,
no third-party asset, and no change to the statistics window, the projection,
or the read budget.

Identifier: `plans/implementation/public-deployment/020-public-surface-default-palette-type-system-and-reading-rhythm.md`.

User or operator value: an operator who never opens the editor ships a public
site that reads as composed rather than inherited, and a developer visiting it
can find the endpoint, the credential form, the streaming contract, and the
operator's disclosure boundary without hunting through the page.

Exit conditions: an empty stored theme renders the code-owned default and
`console` renders `[dashboard].theme`; an unknown stored name normalises to
the public default; a theme-projected neutral is capped at 12% saturation and a
stored colour is never capped; the designed surface and control boundary are
served as written rather than replaced by the derivation; every heading renders
in the UI sans stack and monospace appears only on code, labels, metrics, and
navigation; at most four elements per page carry a raised shadow; the
navigation occupies one row; every interactive element carries a focus ring and
a 44px target; the shell carries a skip link with a reachable target; no page
scrolls horizontally; no public page contains a script element or a third-party
asset; the landing page reads no statistics; and a `local` instance is
behaviourally identical to the baseline.

Deferred work: a live public model catalogue, a public status feed, per-page
theming, a visitor-facing theme toggle, an operator-editable transparency
statement, and any restyling of the console's layout.

### Milestone 21 — Console plan authoring and a pricing page built from real prices

Class: capability

Objective: an operator authors and prices a plan in the console, lists it, and
the public pricing page renders that plan's offer beside the metered rates the
active tariff revision actually charges - with no provider identity and no plan
internals published.

Dependencies: M003 (hard) - the durable plan bundle and its limits are the
object this milestone authors, and M003 is closed. M005 and M015 (hard) - the
public site surface and the console content editor are where the page and its
editor live, and both are closed. ADR-0023 is accepted, so the offer
projection, the rate projection, the upper-bound rule, and the console-authoring
boundary are settled. M007 and M009 are soft, because the tariff already exists
and is revisioned.

Deliverable boundary: a create form and a per-plan edit form on `/admin/plans`
that call the existing service through the browser session fence; a reviewed
offer projection on `PublicPlan` and a provider-free projection of the active
tariff revision; a pricing page rebuilt as plan cards with an offer block, a
per-model rate table, and an intake-aware call to action; the stylesheet rules
those blocks need; and the guards that keep provider, account, profile, and
enforcement facts off the page. No migration, no configuration leaf, no new
store, no public plan-detail route, no checkout link, and no change to the
settlement boundary or the tariff revision semantics.

Identifier: `plans/implementation/public-deployment/021-console-plan-authoring-and-public-pricing.md`.

User or operator value: an operator changes a price from the console, and a
visitor compares plans by what they include and what metered usage costs,
without either of them learning which provider serves a model.

Exit conditions: a plan created in the console with limits appears on the public
page once listed and disappears when unlisted; the page renders the plan price
and interval, its caps per window, and the active revision's per-model rates per
million tokens; a model with two provider rates publishes the higher component
and the upper-bound marker; no page or projection carries a provider id, an
account id, a cost, a profile id, or an enforcement mode; the call to action
follows the registration setting; and a `local` instance is behaviourally
identical to the baseline.

Deferred work: a public plan-detail route, a checkout link, per-provider rate
comparison, tax and invoice display, and a self-service plan change.

### Milestone 22 — A rollup-backed week and a request-backed day on the public statistics page

Class: capability

Objective: `/site/stats` publishes a week of traffic, tokens, cache share,
per-model share, and a daily series read from `usage_rollups`, beside the
existing day of success, error, latency, and p50/p99 time-to-first-token read
from `requests` - each labelled with its own window, with no caller-controlled
parameter and no new disclosure.

Dependencies: M015 (hard) - the console-editable public site and the existing
public statistics projection with its cache and read budget are where the page
and its guards live, and it is closed. M017 (hard) - the statistics page, its
chart, and its content security policy are the surface this milestone widens,
and it is closed. ADR-0024 is accepted, so the two-window rule, the source
split, the cache-share definition, and the no-parameter rule are settled. M020
is soft, because the page's stylesheet is where the new blocks land.

Deliverable boundary: a rollup-backed week projection and its query family; the
page rebuilt into two labelled windows with a leaderboard carrying each model's
share, a cache-share block, and a daily chart; the stylesheet rules those blocks
need; and the guards that keep the day's SQL unchanged and both windows fixed.
No migration, no configuration leaf, no stored state, no caller-controlled
parameter, no seven-day percentile, and no change to the flush task, the rollup
bucket size, or retention.

Identifier: `plans/implementation/public-deployment/022-rollup-week-and-request-day-on-the-public-statistics-page.md`.

User or operator value: a visitor sees a week of real traffic and a cache
figure on an instance where a single day is a handful of requests, and can
still read the latency percentiles the page already published, without either
window being blended into the other or becoming caller-selectable.

Exit conditions: the page carries *Last 7 days* and *Last 24 hours* and no
figure appears without its window; the week comes from `usage_rollups` and the
day's percentiles from the unchanged `requests` queries; the leaderboard
carries each model's share of the week; the cache share is published as
cache-read over input plus cache-read, beside the absolute counters; no
provider, account, cost, request identity, or geography appears; no query
parameter changes a window, a granularity, or a bound; an instance whose
rollups are empty renders an empty week and an unchanged day; and a `local`
instance is behaviourally identical.

Deferred work: seven-day percentiles, distribution counters in the rollup
writer, a caller-selectable period, a share toggle, and any per-provider or
per-geography breakdown.

### Milestone 23 — Discovery metadata, discovery artefacts, and an instance-aware public surface

Class: capability

Objective: a crawler, a link preview, and a visitor can describe a public page
and find the instance's own pages - a meta description, a canonical URL, and
social tags built from one declared origin, `/site/robots.txt` and
`/site/sitemap.xml` naming exactly what is published, documentation examples
that name the operator's origin instead of `https://gateway.example.com`, and a
same-origin fallback icon on every page.

Dependencies: M005 (hard) - the public site surface and its gate, closed. M017
(hard) - the code-owned documentation vocabulary and its content security
policy, closed. M019 and M020 (soft) - the appearance and the type system the
new markup inherits. ADR-0025 is accepted, so the origin source, the two new
public paths, the sitemap's contents, and the same-origin icon are settled.

Deliverable boundary: shell metadata, the two code-owned discovery documents
behind the existing gate, instance-aware documentation substitution, the
embedded fallback icon, and the guards that keep the paths out of the
profile-blind list and the Host header out of every URL. No migration, no new
configuration leaf, no stored description, no operator-editable social image,
no structured data, and no change to the eight stored slugs or the six
documentation topics.

Identifier: `plans/implementation/public-deployment/023-discovery-metadata-and-instance-aware-surface.md`.

User or operator value: a shared link renders with a description and a title
instead of a bare URL, a search engine can index the public pages without
finding the console, and the documentation stops telling every operator to call
a domain that does not exist.

Exit conditions: a public page carries a meta description and, when an origin is
declared, a canonical URL and social tags; `/site/robots.txt` and
`/site/sitemap.xml` answer under an operator-public profile, name only published
pages, and are not mounted under `local`; the sitemap's URLs are absolute and
its set equals the mounted page set; documentation examples name the declared
origin or no domain at all; every page carries a same-origin fallback icon under
the unchanged policy; and the full matrix is green.

Deferred work: per-page stored descriptions, operator-editable social images,
structured data, hreflang, and crawler verification tokens.

### Milestone 24 — Public statistics when the window is empty

Class: capability

Objective: `/site/stats` serves both published windows on an instance whose
trailing 24-hour request window holds no rows. The day query joins an empty
aggregate, so the two percentile columns arrive NULL while the totals row
requires a number, and the handler turns that into "temporarily unavailable". The
page must instead distinguish an idle window from an unavailable figure, without
changing the window, the sources, or the definitions.

Dependencies: M015 (hard) - the public statistics page, its disclosure columns,
and its read budget, closed. M022 (hard) - the two-window projection and its
source split, closed. ADR-0017 and ADR-0024 are accepted and unchanged, and no
decision is open: the defect is confined to one query and one row contract.

Deliverable boundary: the day-totals query, the totals row contract, and the
regression tests that pin an empty window and an empty database. No migration, no
change to a published window or percentile definition, no new route or parameter,
no new copy beyond the existing summary sentence, and no change to the cache or
the read budget.

Identifier: `plans/implementation/public-deployment/024-public-statistics-when-the-window-is-empty.md`.

User or operator value: a freshly installed or quiet instance shows a real, if
empty, page instead of an apology, and an operator can tell an idle instance from
a broken page.

Exit conditions: an instance with no request in the trailing 24 hours serves
`/site/stats` with both windows rendered, no unavailable note, and no
`public statistics read failed` warning; every numeric column is non-null on an
empty window; a genuine database failure still renders the unavailable note; and
the full matrix is green.

Deferred work: the mobile chart geometry and documentation tables (M026), a
dedicated zero-traffic presentation beyond the existing summary, and any redesign
of the page's loading or error handling.

### Milestone 25 — Metering a member on an operator-public instance

Class: invariant

Objective: on an operator-public profile no non-administrator member is
unmetered. Self-service registration creates a member with no profile and no
budget rule, an empty rate tier inherits no ceiling, and a hard budget needs an
explicit `enforcement = hard`, so a member's request, token, and concurrency
ceilings are all absent. One code-owned conservative tier must apply when the
whole resolved tier is empty, be stated to the operator, and leave every explicit
operator ceiling exactly as configured.

Dependencies: M001, M005, M006, and M015 (hard), closed - the profile
prerequisites, the public site, registration, and the console surface. M012
(member rate tiers) and M014 (funding-source tiers) are also hard and are
implemented with their closures pending. ADR-0016 is accepted and its ceiling
sets and funding-source spend order are unchanged.

Deliverable boundary: one effective-tier resolution for operator-public,
non-administrator requests, the three limiter consumers fed from that single
resolution, an operator-visible statement of the default, and the documentation
and tests. No migration, no configuration leaf, no new durable state, no change
to `resolve_rate_tier`'s signature, and no automatic plan or budget provisioning
at registration.

Identifier: `plans/implementation/public-deployment/025-metering-a-member-on-an-operator-public-instance.md`.

User or operator value: a public operator can open registration without
publishing an unmetered inference endpoint, and a member still receives a usable
ceiling instead of a refusal.

Exit conditions: a fresh operator-public instance with zero profiles and zero
budget rules cannot serve a member request with no request, token, or concurrency
ceiling; the default is exactly two concurrent requests, thirty requests per
minute, and twenty thousand tokens per second, stated in the console and at
startup; an explicitly configured tier is enforced exactly as configured;
`local` profiles and administrators are unchanged; and no migration,
configuration leaf, or new durable state exists.

Deferred work: a default spend ceiling, since a hard cap without an operator
tariff and a client-declared output bound would refuse ordinary clients with
`hard_budget_not_enforceable`; automatic plan or budget provisioning at
registration; and a startup refusal when no durable budget row exists.

### Milestone 26 — Mobile legibility of the public surface

Class: polish

Objective: at 320-430px every public page keeps its content readable. A
documentation facts table crushes a two-column API path into `GET /v1/mod els`,
the statistics chart renders its labels near four and a half CSS pixels because a
960-unit canvas is scaled to the viewport, the one-row navigation scrolls past
its last link with no cue that it continues, and several block-level targets sit
under the 44px rule. Desktop composition does not change.

Dependencies: M017, M019, M020, and M023 (hard) - the documentation vocabulary,
the operator-settable appearance, the code-owned palette and type system, and the
discovery metadata, all closed. M020's one-row scrolling navigation, its 44px
rule, and its skip link are kept; this milestone makes them true at phone widths
rather than replacing them.

Deliverable boundary: the documentation facts table at narrow widths, the chart's
rendered label size, the navigation's continuation cue, block-level target
heights, the falsified cookie sentence in the deployment documentation, and the
static guards that pin them. No responsive menu, no sticky header, no chart
redesign, no new chart data, no stored or generated image, and no change to the
pricing or statistics projections.

Identifier: `plans/implementation/public-deployment/026-mobile-legibility-of-the-public-surface.md`.

User or operator value: a visitor who opens a shared link on a phone can read an
endpoint path, read a chart label, reach the last navigation link, and tap a
target without missing it.

Exit conditions: at 320, 360, and 390 zero document-level horizontal overflow on
the twelve public routes, `GET /v1/models` and `GET /v1/healthz` render
unbroken, chart labels render at least 9px, no block-level target is under 44px,
and the navigation shows a continuation cue with its last link reachable by
focus; at 1440 no visual change to the hero, bands, cards, tables, chart, or
footer; and no script, third-party asset, content security policy, route, or
vocabulary change.

Deferred work: a responsive navigation menu or a second control, a sticky header,
a chart redesign, and any stored social image.

### Milestone 27 — Operator-public startup truth for ingress and origin

Class: polish

Objective: an operator who selects an operator-public profile is told at startup
and in `check-config` the two things they must own and may have missed: a
listener on a non-loopback address that terminates plaintext while no proxy is
declared, and a `public-paid` profile that declared no origin, which silently
removes the canonical link, the social tags, and the sitemap.

Dependencies: M001, M005, M017, and M023 (hard) - the profile prerequisites and
the public surface with its discovery artefacts and one declared origin, all
closed. ADR-0013 keeps TLS termination and ingress operator-owned, and ADR-0025
keeps one declared origin as the only source of an absolute public URL.

Deliverable boundary: one startup diagnostic, one `check-config` line, the origin
prerequisite that `public-paid` lacks, and the documentation and tests. No
listener, no certificate handling, no proxy, no host allowlist, no CORS, and no
access log - the inert access-log leaves belong to Security Hardening M002.

Identifier: `plans/implementation/public-deployment/027-operator-public-startup-truth-for-ingress-and-origin.md`.

User or operator value: an operator learns about a missing reverse proxy and a
missing origin from the process they just started instead of from a visitor
report or an empty sitemap.

Exit conditions: a `public-paid` configuration with no declared origin refuses
with the configuration key named, and with the leaf set the sitemap and the
canonical link are present; a non-loopback operator-public listener with no
declared proxy logs one secret-free warning per start and prints the listener
line in `check-config`; a loopback listener, a declared proxy, and a `local`
profile emit neither; and no TLS, ACME, proxy, route, or configuration leaf is
added.

Deferred work: TLS termination and certificate management, a host allowlist,
CORS, and access logging, which belong to Security Hardening M002 and to the
operator's own edge.

### Milestone 28 — The precision public surface and operator-authored Markdown pages

Class: capability

Objective: the public face of an operator-public instance reads as a product a
developer judges on protocol and figures rather than as a novelty, and the
operator can publish pages of their own in Markdown without a release. The
surface drops the ornamental pixel register - the marquee ticker, the scanline
overlay, the grid wallpaper, the per-panel offset shadow, and the pixel icon
sprites - and keeps the brand mark as its one pixel accent; a quiet,
token-driven design system takes its place and the composition is authored for a
phone first. The operator gains a Markdown page store, a bounded public
namespace, and a console editor with a server-rendered preview.

Dependencies: M005, M015, M017, M019, M020, M023, and M026 (hard) - the public
site surface and its gate, the stored page vocabulary and its console editor,
the code-owned documentation section, the operator-settable appearance, the
code-owned palette and type system, the discovery metadata and the one declared
origin, and the mobile legibility work, all closed. ADR-0026 and ADR-0027 are
accepted, so the design system and the operator-page boundary are settled.

Deliverable boundary: the public stylesheet and its tokens, the public markup
for the landing, documentation, pricing, statistics, and about surfaces, the
operator Markdown page store and its one additive migration, the
`/site/pages/{slug}` namespace and its bounded public-path rule, the
navigation, footer, and sitemap entries for an operator page, the console
editor with its preview, the revised tooling guards, and the documentation.

Identifier: `plans/implementation/public-deployment/028-precision-public-surface-and-operator-markdown-pages.md`.

User or operator value: a visitor sees a calm, legible, developer-facing
product surface that reads correctly on a phone; an operator publishes a
migration guide, an integration note, or a status explainer from the console,
in Markdown, and sees exactly what a visitor will see before they publish it.

Exit conditions: the stylesheet declares no marquee, no scanline overlay, no
grid wallpaper, no pixel arrow sprite, and no pixel beacon, while the brand
mark remains a server-drawn pixel sprite; the raised tier is still capped at
four rules and a panel is a hairline rather than a shadow; every animation
still sits inside the reduced-motion guard; no public page carries a script, a
font download, or a third-party asset; the 44px target floor, the one-row
scrolling navigation, the skip link, the focus ring, and the bounded table and
chart scrollers survive at 320, 360, and 390 with zero document overflow; the
operator pages live in their own table and the eight fixed slugs and their
`CHECK` constraint are unchanged; a disabled page is not served, a closed
profile serves none, and an unknown slug answers not found; `/site/pages/`,
`/site/pages/a/b`, and `/site/pages/Bad` are not public paths; a stored body
renders through a closed tag set, so raw HTML is escaped, a `javascript:` link
renders with no `href`, a protocol-relative or `data:` URL is refused, and an
image URL must be same-origin; the console write is administrator-fenced,
session-CSRF-checked, and audited, and the preview renders through the same
parser and renderer as the public page; the sitemap lists an enabled operator
page and is built from the stored rows rather than from a second list; and no
configuration leaf is added, `local` mounts no public route, and reads no
operator page.

Deferred work: per-page theming, custom templates, custom routes, embeds, a
file-upload surface, a visitor-facing theme toggle, a web font, a script, and a
third-party asset.

### Milestone 29 — An interactive public statistics page without script

Class: polish

Objective: the published statistics become explorable rather than merely
readable. The visitor gains a metric control over the traffic, a tooltip on
every bucket of the charts, a table aligned with the chart's own axis, a
share bar per model, and a cross-highlight between the chart and the table -
all of it markup and a stylesheet, because the public surface may not run a
program and may not load anything. The two fixed windows, their labels, their
sources, their bounds, the read budget, the cache, and the disclosure
boundary are untouched.

Dependencies: M015, M017, M022, and M028 (hard) - the stored public content
and its console editor, the code-owned documentation section, the two-window
statistics projection, and the precision design system, all closed. ADR-0028
is accepted, so the interaction model is settled: no program, no parameter,
no new fact.

Deliverable boundary: the statistics renderers in
`rust/src/server/public_site.rs`, the interaction rules in the public
stylesheet, one new Rust integration target, one new tooling guard, and the
documentation.

Identifier: `plans/implementation/public-deployment/029-interactive-public-statistics-without-script.md`.

User or operator value: a visitor can ask the published traffic a question
and read the answer, and an operator's visitors can do the same without the
instance loading a script or a third-party asset to make it possible.

Exit conditions: the statistics page carries a native radio group over the
four published metrics - requests, errors, input tokens, and output tokens -
and exactly the checked option's view is on screen, switched by a stylesheet
rule rather than by a program; every bucket of both charts reveals its own
figures on hover or keyboard focus; the traffic panel carries a table whose
rows are the chart's buckets and whose columns are the chart's series, with
the folded remainder and the bucket total beside them; the week leaderboard
carries a share bar per model; hovering a table column header emphasises that
series in the chart and hovering a chart bucket emphasises that row in the
table; no page under `/site` carries a script, an event handler, an external
resource, or a query parameter, and the content security policy is unchanged;
the two windows, their labels, their figures, the read budget, the cache, and
the disclosure boundary are unchanged; the statistics switch still defaults to
off; the document overflow is zero at a phone width, the control is one
scrolling row, and every control meets the forty-four pixel target floor and
the visible focus ring; and no migration, configuration leaf, stored state,
route, or query parameter is added.

Deferred work: a visitor-facing theme toggle, a web font, a script, a
third-party asset, a visitor-chosen period or granularity, a cost or
geography projection, and a metric control on the request-backed day window.

### Milestone 30 — Corrective pass on the public statistics interaction

Class: polish

Objective: close the two defects a post-closure review of milestone 29 found
in the statistics interaction. The chart-to-table cross-highlight covers every
daily bucket the week projection can produce, so the newest day's column
highlights its row again, and the chart-aligned table states which models its
rows and Total column cover, so a reader cannot take the series total for the
window total. No window, projection, route, policy, or stored state changes.

Dependencies: M029 (hard) - closed, and the milestone whose interaction this
repairs. ADR-0028 is accepted and stands unamended: this pass closes two of
that milestone's exit conditions under its decisions 4 and 7 rather than
deciding anything new.

Deliverable boundary: the interaction rules in the public stylesheet, the
aligned table's caption in the statistics renderer, the regression evidence in
the existing Rust integration target and tooling guard, and the documentation.

Identifier: `plans/implementation/public-deployment/030-corrective-public-statistics-interaction.md`.

User or operator value: the exploration milestone 29 added works on the
newest day of the published week, which is the column a visitor looks at
first, and the figures a visitor adds up reconcile with the figures the page
states.

Exit conditions: every bucket index the week series can emit has a matching
cross-highlight rule; a reader can tell that the table's rows and Total column
cover the published series rather than the whole window; the full verification
matrix passes with the existing public-site and statistics suites unchanged;
and no migration, configuration leaf, stored state, route, query parameter,
projection, or window changed.

Deferred work: a `:has()` fallback for an engine that supports the stylesheet
but not the selector, the day window's hover-only bucket tooltips, and any
widening of the published series beyond its present bound.

### Milestone 31 — Each model's own figures, a leaderboard, and a methodology

Class: polish

Objective: the published week says what each model carried, not only how
many calls it answered. Every model's own token total and its share of the
window, its cache-read and cache-write counters, its cache read share and
its mean upstream latency reach the page; a ranked leaderboard puts those
figures in front of the complete rows; and a code-owned methodology block
defines every figure the page publishes. No window changes, no
caller-controlled period, no new store, no new state, and no program.

Dependencies: M015, M017, M022, and M028 (hard) - the stored public content
and its console editor, the code-owned documentation section, the two-window
statistics projection, and the precision design system, all closed. ADR-0029
is accepted and qualifies ADR-0024's published figure set; the counters
themselves were already inside ADR-0024 decision 2's allowlist, so the
projection does not widen.

Deliverable boundary: the per-model week query and its published row in
`rust/src/db/repositories.rs` and `rust/src/public_stats.rs`, the
statistics renderer and the public stylesheet in
`rust/src/server/public_site.rs` and `rust/src/public_site.rs`, one new
Rust integration target, the tooling guard, and the documentation.

Identifier: `plans/implementation/public-deployment/031-per-model-figures-a-leaderboard-and-a-methodology.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`, and each milestone's
implementation plan names which capture carries which section.

User or operator value: an operator's visitors can see which model carried
the traffic in tokens rather than in calls, how much of a model's input
came from a provider cache, and how long that model took on average -
facts an instance already records and did not publish.

Exit conditions: each published model carries its tokens, its share of the
window's tokens, its cache-read and cache-write counters, its cache read
share and its mean upstream latency; the leaderboard ranks the published
models by their traffic and every figure on a card is text; the page
carries a methodology block that defines every figure it publishes; the
cache read share keeps its definition and is never called a hit rate; no
provider, account, member, cost, byte count, error text or geography
reaches the page; the surface stays script-free with its content security
policy unchanged; the two windows, the metric control, the read budget and
the cache are unchanged; and no migration, configuration leaf, stored state,
route or query parameter is added.

Deferred work: the change against a preceding period, which milestone 32
published; the trailing thirty-day window, which milestone 33 published
behind the window control ADR-0030 took; a visitor-chosen period, which
would qualify ADR-0024 decisions 4 and 8 and needs a decision of its own;
and every figure of the reference guide this store does not hold, as
milestone 32 records.

### Milestone 32 — A fixed preceding period and the change against it

Class: polish

Objective: a reader can tell whether a model is growing or shrinking. Each
published model carries the change in its token volume against the same
seven-day window one period earlier, read from the same aggregate store.
The comparison period is fixed and stated on the page: the seven days that
end where the published week begins. No visitor chooses it, and it is not a
third published window.

Dependencies: M031 (hard) - the token totals this milestone compares are
published there. M015, M017, M022, and M028 (hard) - all closed. ADR-0029
is accepted, and its decision 5 is this milestone's work; its decision 6
keeps the two published windows in force for now.

Deliverable boundary: the preceding-period query and the published row in
`rust/src/db/repositories.rs` and `rust/src/public_stats.rs`, the change
figure and its definition in the statistics renderer, the unit tests in
`rust/src/public_stats.rs`, the Rust integration target and the tooling
guard, and the documentation.

Identifier: `plans/implementation/public-deployment/032-a-fixed-preceding-period-and-the-change-against-it.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`, and each milestone's
implementation plan names which capture carries which section.

User or operator value: a visitor reads the direction of a model's traffic
without reading two windows side by side, and an operator sees which model
is gaining or losing the traffic their instance carries.

Exit conditions: each published model carries the change in its token
volume against the seven-day window one period earlier, with the sign
carrying the direction; a model with no traffic in the preceding period
carries no change rather than a percentage of zero; the comparison period
is fixed, parameter-free, stated on the page, and bounded by the same model
set the rows carry; the comparison stays inside the disclosure boundary;
the two published windows, the metric control, the read budget and the
cache are otherwise unchanged; and no migration, configuration leaf, stored
state, route or query parameter is added.

Deferred work: a visitor-chosen period, which would qualify ADR-0024
decision 4 and needs a decision of its own - the reference guide's
daily-or-weekly control is answered by the window control ADR-0030 took,
which chooses between three fixed windows and carries no state; and the
reference guide's remaining facts, each deferred with the condition it needs
- unique users and weekly retention, whose member dimension the request log
does carry and the aggregate store does not: the request insert binds
`requests.user_id` for member-attributed traffic (migration `0057` added
the column), so a distinct-member count is computable over the
request-backed day, while the rollup's key holds no member, so the week and
the month need either a member-keyed aggregate or a bounded request scan,
and publishing any member-derived count needs a decision of its own because
a small denominator re-identifies a member; market share by provider, whose
dimension the aggregate store still keeps - `usage_rollups` keys on
`provider_id` (migration `0032`) while the public projection groups by
model alone and forbids the column - so it needs a disclosure decision
rather than a new store, and by model author, whose mapping the repository
does not hold: `models` carries a provider and advisory source metadata but
no author, and the model-info layer's `family` is a catalogue's or an
operator's label rather than a stored authorship fact; cost per session,
whose figure the budget stores already keep per member and window -
`user_budget_usage` carries `cost_microdollars` (migration `0070`) - while
the request log records no inference session, so it needs a session
definition and a decision to publish cost at all, since cost is on the
public projection's forbidden column list; a geographic breakdown, whose
address the request log does not keep: the `requests.client_ip` column
(migration `0019`) has no writer, so the console's own LAN panel, which
groups by that column and coalesces an empty address to `unknown`, can
only find `unknown`, and the breakdown needs an ingress change, a
geolocation source the repository does not carry, and a decision to publish
geography; benchmark scores, which the model-info sources carry -
`openrouter` is on by default and `artificial_analysis` and `huggingface`
are off - so they need a source the operator enables and a decision to
publish a third party's score for a model rather than this instance's
measurement; and per-model and comparison pages, whose store side the rollup
already carries and whose route side `is_public_site_path` lists one exact
literal at a time.

Each of those facts is now registered as a milestone of its own, and each
one is active on the decision it needed rather than on code: M035 (a
caller-chosen period) at
`plans/implementation/public-deployment/035-a-caller-chosen-statistics-window.md`,
M036 (unique users and weekly-retention) at
`plans/implementation/public-deployment/036-unique-users-and-weekly-retention.md`,
M037 (market share by provider) at
`plans/implementation/public-deployment/037-market-share-by-provider.md`,
M038 (market share by model author) at
`plans/implementation/public-deployment/038-market-share-by-model-author.md`,
M039 (cost per session) at
`plans/implementation/public-deployment/039-cost-per-session.md`, M040 (a
geographic breakdown) at
`plans/implementation/public-deployment/040-a-geographic-breakdown.md`, M041
(benchmark scores) at
`plans/implementation/public-deployment/041-benchmark-scores.md`, M042
(per-model and comparison pages) at
`plans/implementation/public-deployment/042-per-model-and-comparison-pages.md`,
and M043 (a percentile over the thirty-day window) at
`plans/implementation/public-deployment/043-a-percentile-over-the-thirty-day-window.md`.
ADR-0032 is the accepted record for the six disclosure milestones M036 to
M041, and ADR-0031, ADR-0033, and ADR-0034 are the accepted records for
M035, M042, and M043 respectively, because a period a caller may name, a
route family, and an aggregate distribution are different kinds of
decision.

### Milestone 33 — The trailing thirty-day window

Class: polish

Objective: the page publishes a third fixed window beside the two it
already publishes - the trailing thirty days, read from the same aggregate
store, stated with the same discipline as the other two, and chosen with a
control that carries no state.

Dependencies: M031 and M032 (hard) - the model's own figures and the
comparison they carry are published there. ADR-0029 decision 6 defers the
trailing thirty days to a later milestone under that record, and this is
that milestone; ADR-0030 takes that window and qualifies the window control
with it, so the decision is taken and no further architecture decision is
outstanding.

Deliverable boundary: the third window's constant and its queries in
`rust/src/public_stats.rs` and `rust/src/db/repositories.rs`, the third
panel and the control in the statistics renderer, the cross-highlight's
rule set and its derived bound in the public stylesheet and the tooling
guard, one new Rust integration target, and the documentation.

Identifier: `plans/implementation/public-deployment/033-the-trailing-thirty-day-window.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`, and each milestone's
implementation plan names which capture carries which section.

User or operator value: a visitor sees a month of traffic beside a week of
traffic, and an operator's own traffic is judged over a span that matches
how their members work.

Exit conditions: the page publishes a third labelled window with its own
figures and its own source statement; the three windows are chosen with a
native radio group that carries no parameter and no state and exactly the
checked panel is on screen; the third window's chart and aligned table
agree and the cross-highlight covers every bucket it can produce, with the
bound derived from the window constant; every new query groups by model
alone; the surface stays script-free with its content security policy
unchanged; and no migration, configuration leaf, stored state, route or
query parameter is added.

Deferred work: the reference guide's remaining facts, as milestone 32
records them, and a percentile over the thirty-day window, which the
aggregate store cannot produce because it keeps a sum rather than a
distribution. The reference guide's daily-or-weekly control is the window
control this milestone publishes, so it is no longer deferred.
The percentile is registered as milestone 43 at
`plans/implementation/public-deployment/043-a-percentile-over-the-thirty-day-window.md`,
which is blocked on the decision about the distribution the aggregate store
must carry; the remaining facts are registered as milestone 32 now records
them.

### Milestone 34 — The methodology in one sentence each

Class: polish

Objective: the public statistics page's methodology block states what each
published figure means in one sentence at most, so a reader finds the
definition without reading an essay to get to it.

Dependencies: M031 and M033 (hard) - the block and the third window it
names are published there. ADR-0029 decision 4 is the contract: the block
states each published figure's definition, and a one-sentence definition
still does. No new decision is outstanding.

Deliverable boundary: the ten definitions in
`rust/src/server/public_site.rs::render_stats_methodology`, the Rust
target's asserted definitions, one tooling guard that pins the
one-sentence rule, and the documentation.

Identifier: `plans/implementation/public-deployment/034-the-methodology-in-one-sentence-each.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`, and `ref_5.png` is the
methodology table whose one-line-per-figure shape this milestone's copy
follows.

User or operator value: a visitor reads a definition, not a paragraph, and
the page says the same thing about every figure instead of making three
figures the long ones.

Exit conditions: every definition is one sentence at most and the block
defines the same ten published figures; the served page carries the
shortened definitions; a tooling guard fails against a two-sentence
definition; the figures, the disclosure boundary, the script-free surface,
the read budget and the cache are unchanged; and no migration,
configuration leaf, stored state, route or query parameter is added.

Deferred work: the reference guide's remaining facts, as milestone 32
records them. The reference's methodology table is the shape this copy
follows, so nothing about it stays deferred.

### Milestone 35 — A caller-chosen statistics window

Class: capability

Objective: let a visitor name the period the statistics page reports, so the
page can answer a question about a period no trailing window covers.

Dependencies: M031 and M033 (hard) — the published figures and the window
control this milestone replaces are published there, and both are closed.
ADR-0024 decision 8, ADR-0028 decision 3, ADR-0030 decisions 2 and 3, and
ADR-0017 decision 6 forbid exactly what this milestone proposes.
ADR-0031 is accepted and governs this choice: it defines the closed period
vocabulary and bounds, validates each supplied token before querying, selects
the store and granularity by span, and keys the cache by period. It keeps the
read budget unchanged and exact percentiles exclusive to 24h. No new decision
is outstanding.

Deliverable boundary: the period parameter and its parser, the window
binding in the projection queries in `rust/src/public_stats.rs` and
`rust/src/db/repositories.rs`, the cache key and the read-budget accounting,
the period labelling and control in `rust/src/server/public_site.rs`, the
guards, and the documentation.

Identifier: `plans/implementation/public-deployment/035-a-caller-chosen-statistics-window.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`; `ref_1.png` is the
model-data header with the reference's own daily-or-weekly control, which
ADR-0030 already answered, and this milestone deliberately goes beyond it.

User or operator value: a reader asks about a period the three trailing
windows cannot answer — the quarter before a release, the calendar month
that ended — and an operator can show a visitor the traffic of a period they
chose.

Exit conditions: a visitor names a period and the page reports that period's
figures, labelled with the period they belong to; the named period's figures
equal the fixed window's figures over the same span; an out-of-range,
unparsable, or unanswerable period is refused with a typed outcome and
publishes no figure; the read budget, the cache, the model bound, and the
granularity are unchanged; the disclosure boundary and the script-free
surface are unchanged; and no stored state, configuration leaf, or migration
is added unless the accepted ADR required one.

Deferred work: the reference guide's remaining facts, as milestone 32
records them and now points at by plan.

### Milestone 36 — Unique users and weekly retention

Class: capability

Objective: publish how many distinct members used the instance over a
published window, and what share of a cohort came back in a later window.

Dependencies: M031 (hard) — the published figures and the methodology block
these two definitions join are published there, and it is closed. ADR-0029
decision 7 keeps both figures out, and ADR-0017 decision 5 keeps the
projection free of member identity.
ADR-0032 decisions 1 and 2 are accepted and govern these figures: unique
members are counted over the request-backed 24-hour window with a five-member
minimum; retention uses the first-seven-day cohort within the fixed 30-day
request-backed window and the same minimum. No new decision is outstanding.

Deliverable boundary: the member-keyed aggregate and its flush if the
accepted ADR requires one, the distinct-member count and the retention
figure in the projection queries, the panels and their one-sentence
definitions in `rust/src/server/public_site.rs`, the guards, and the
documentation.

Identifier: `plans/implementation/public-deployment/036-unique-users-and-weekly-retention.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`; `ref_2.png` is the
new-models, unique-users and weekly-retention sections this milestone
answers.

User or operator value: a reader can tell how many people an instance
actually serves, which is the first question a shared instance raises, and an
operator can see whether the members who signed up are the members who
stay.

Exit conditions: the page publishes a distinct-member count and a retention
figure, each labelled with its window and defined in one sentence; a window
below the accepted ADR's minimum denominator publishes no count and states
that it was withheld; no member is identified; shared-key traffic is
excluded from the count and the exclusion is stated; the published models,
their windows, their figures, the read budget, the cache, and the script-free
surface are unchanged; and no stored state, configuration leaf, or migration
is added unless the accepted ADR required one.

Deferred work: the reference guide's remaining facts, as milestone 32
records them and now points at by plan.

### Milestone 37 — Market share by provider

Class: capability

Objective: publish which providers carried the traffic behind the published
models, as a share of the window.

Dependencies: M031 (hard) — the published figures and the store this share is
read from are published there, and it is closed. ADR-0024 decision 2 sums the
provider dimension away on purpose and ADR-0017 decision 5 keeps the
projection grouped by model alone.
ADR-0032 decision 3 is accepted and governs the share; ADR-0035 qualifies
it: it is the percentage of requests grouped by provider over the
aggregate-backed periods in ADR-0031's closed period vocabulary — `2d`, `7d`,
`14d`, and `30d`; request-backed periods publish no provider share. The
share's measure, derivation from the aggregate store, and disclosure rule are
unchanged. Shares below one percent are grouped as *Other providers*; no
model-level provider or account-level fact is published. No new decision is
outstanding.

Deliverable boundary: the provider grouping query in
`rust/src/db/repositories.rs`, the panel and its one-sentence definition in
`rust/src/server/public_site.rs`, the revised forbidden-column guard, and the
documentation.

Identifier: `plans/implementation/public-deployment/037-market-share-by-provider.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`; `ref_4.png` is the
cache-ratio tail with the market-share section this milestone answers for the
provider dimension.

User or operator value: a reader can see whether an instance's traffic
concentrates on one upstream, and an operator can see which provider their
members actually reach.

Exit conditions: the page publishes a provider share for a published window,
labelled with that window and defined in one sentence; the shares sum to the
window's total; no account, credential, cost, byte count, error text,
request identity, or member reaches the page; the provider-free projections
stay provider-free; the published models, their windows, their figures, the
read budget, the cache, and the script-free surface are unchanged; and no
stored state, configuration leaf, or migration is added unless the accepted
ADR required one.

Deferred work: the reference guide's remaining facts, as milestone 32
records them and now points at by plan.

### Milestone 38 — Market share by model author

Class: capability

Objective: publish which authors' models carried the traffic, as a share of
the window, over a mapping the instance owns.

Dependencies: M031 (hard) — the published figures and the store this share is
read from are published there, and it is closed. ADR-0029 decision 7 keeps
market share by author out, and ADR-0017 decision 5 keeps the projection
grouped by model alone.
ADR-0032 decision 4 is accepted and governs the share: the model-id-to-
author map is operator-configured in `[public_stats].model_authors`, unmapped
traffic stays in an *Unmapped models* row, and the page states the mapping is
operator-set. No new decision is outstanding.

Deliverable boundary: the mapping in the shape the accepted ADR chose, the
author grouping query in `rust/src/db/repositories.rs`, the panel and its
one-sentence definition in `rust/src/server/public_site.rs`, the guards, and
the documentation.

Identifier: `plans/implementation/public-deployment/038-market-share-by-model-author.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`; `ref_4.png` is the
cache-ratio tail with the market-share section this milestone answers for the
author dimension.

User or operator value: a reader can see the shape of an ecosystem behind a
model's name, and an operator can see whether their instance's traffic
depends on one author's models.

Exit conditions: the page publishes an author share for a published window,
labelled with that window and defined in one sentence; the shares sum to the
window's total; a model with no mapping is published as unmapped and is
never assigned by inference; a model resolves to exactly one author; the
mapping's authority is stated on the page; the provider-free projections stay
provider-free; and no stored state or configuration leaf is added unless the
accepted ADR chose one.

Deferred work: the reference guide's remaining facts, as milestone 32
records them and now points at by plan.

### Milestone 39 — Cost per session

Class: capability

Objective: publish what a session of use costs the instance, beside the
per-model and per-window figures the page already publishes.

Dependencies: M031 (hard) — the published figures and the methodology block
this definition joins are published there, and it is closed. ADR-0024
decision 2 forbids the cost column, ADR-0017 decision 5 keeps the projection
free of cost, and ADR-0029 decision 7 keeps the figure out.
ADR-0032 decision 5 is accepted and closes this item by refusing any
cost-per-session figure. Because nothing is published, it deliberately does
not decide a session boundary, currency, unit, suppression rule, or rounding
rule; the reference figure is not reproduced. No new decision is
outstanding.

Deliverable boundary: the session derivation and the cost projection, the
panel and its one-sentence definition in `rust/src/server/public_site.rs`,
the revised forbidden-column guard, and the documentation.

Identifier: `plans/implementation/public-deployment/039-cost-per-session.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`; `ref_3.png` is the retention
tail with session cost, token cost and cache ratio this milestone answers
for the session dimension.

User or operator value: a reader can see what the traffic they caused costs,
and an operator can see what a member's work costs the instance.

Exit conditions: the page publishes a cost per session for a published
window, labelled with that window, its unit, and its definition; the page
states what a session is and what the cost covers; a session below the
accepted ADR's threshold is withheld and the withheld state names the reason;
no published figure is derived from a settlement record and no published cost
becomes a price, a quote, or a charge; the billing paths are unchanged; and
no stored state, configuration leaf, or migration is added unless the
accepted ADR required one.

Deferred work: the reference guide's remaining facts, as milestone 32
records them and now points at by plan.

### Milestone 40 — A geographic breakdown

Class: capability

Objective: publish where the traffic behind the published windows comes from,
as a share of the window, at the granularity the accepted ADR admits.

Dependencies: M031 (hard) — the published figures and the store this share is
read from are published there, and it is closed. ADR-0024 decision 2 forbids
the geography-bearing dimensions, and ADR-0017 decision 5 keeps the
projection free of geography.
ADR-0032 decision 6 is accepted and governs the share: it is country-only,
uses the bundled address-to-country asset at write time, stores no raw
address, applies the configured trusted-proxy rule, and groups countries
below five requests in the window as *Other countries*. No new decision is
outstanding.

Deliverable boundary: the ingress change that records a client address, the
geolocation source and the derivation, the region-keyed aggregate if the
accepted ADR requires one, the panel and its one-sentence definition in
`rust/src/server/public_site.rs`, the guards, and the documentation.

Identifier: `plans/implementation/public-deployment/040-a-geographic-breakdown.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`; `ref_4.png` is the
cache-ratio tail with the geographic breakdown this milestone answers.

User or operator value: a reader can see where an instance's users are, and
an operator can see that traffic is not coming from where they assumed.

Exit conditions: the page publishes a geographic share for a published window,
labelled with that window, its granularity, and its definition; the shares
sum to the window's total and a region below the accepted ADR's minimum
traffic is not published; no raw address reaches the page or the aggregate
store; an untrusted forwarded address is never believed and the trust rule is
documented; the admission, publication, and settlement paths are unchanged;
and no stored state, configuration leaf, or migration is added unless the
accepted ADR required one.

Deferred work: the reference guide's remaining facts, as milestone 32
records them and now points at by plan.

### Milestone 41 — Benchmark scores

Class: capability

Objective: publish, beside a model's own figures, the benchmark scores the
instance already collects for it, credited to the party that produced them.

Dependencies: M031 (hard) — the published figures and the model rows the
score sits beside are published there, and it is closed. ADR-0029 decision 7
keeps benchmark scores out, and ADR-0017 decision 5 holds that the
interaction publishes no column the projection does not already select.
ADR-0032 decision 7 is accepted and governs the scores: cached third-party
metadata is shown with its source and observation age in a separate panel,
not as a traffic measurement; hidden sources produce no score, and missing
metadata is an empty state. No new decision is outstanding.

Deliverable boundary: the read from the model-info store, the panel and its
one-sentence definition in `rust/src/server/public_site.rs`, the guards, and
the documentation.

Identifier: `plans/implementation/public-deployment/041-benchmark-scores.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`; `ref_4.png` is the
cache-ratio tail with the benchmarks section this milestone answers.

User or operator value: a reader can see how a model has been evaluated
elsewhere, beside what it actually did on this instance, without the two
being read as the same kind of fact.

Exit conditions: the page publishes a benchmark score for a model, labelled
with its source, its age, and its definition; a published score is never
presented as this instance's measurement and never influences routing,
pricing, or admission; a model whose operator hid its benchmark sources
publishes no score; serving the page makes no outbound request; the
disclosure boundary and the script-free surface are unchanged; and no
stored state, configuration leaf, or migration is added unless the accepted
ADR required one.

Deferred work: the reference guide's remaining facts, as milestone 32
records them and now points at by plan.

### Milestone 42 — Per-model and comparison pages

Class: capability

Objective: publish a page per model and a page that compares two models, so
a reader can read about one model or read two against each other.

Dependencies: M031 and M033 (hard) — the per-model figures and the window
control these pages sit beside are published there, and both are closed.
ADR-0025 fixes the discovery artefacts and the one declared origin, ADR-0024
decision 8 forbids a query parameter that changes a bound, and ADR-0028
decision 2 refuses a view state in the URL on this surface.
ADR-0033 is accepted and governs these pages: model pages are bounded to
the trailing-week leaderboard of at most twenty-five models; the fixed
`/site/models/compare` route selects its two busiest models server-side; the
sitemap lists only that set, and canonicals use the declared origin. No new
decision is outstanding.

Deliverable boundary: the route family and the profile-gated predicate in
`rust/src/server/middleware.rs`, the per-model and comparison handlers in
`rust/src/server/public_site.rs`, the sitemap and the canonical rule, the
guards, and the documentation.

Identifier: `plans/implementation/public-deployment/042-per-model-and-comparison-pages.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`; `ref_5.png` is the
methodology table and the model comparisons this milestone answers.

User or operator value: a reader reads about the model they care about
instead of finding it in a leaderboard, and an operator can point a visitor
at one model rather than at a page.

Exit conditions: a per-model page publishes that model's own figures over a
published window, labelled with the window and defined in one sentence each;
a comparison publishes two models against each other with no
caller-controlled state the accepted ADR did not admit; the path list stays
exact-literal or is deliberately bounded by the accepted ADR, and a closed
instance mounts none of it; the sitemap lists exactly what the accepted ADR
admits and a canonical is built from the declared origin; the stored page
vocabulary stays at eight slugs and the documentation vocabulary at six
topics; and the disclosure boundary is unchanged.

Deferred work: the reference guide's remaining facts, as milestone 32
records them and now points at by plan.

### Milestone 43 — A percentile over the thirty-day window

Class: capability

Objective: publish the time-to-first-token percentiles over the thirty-day
window beside that window's other figures, so a reader can compare a month's
quality with the day's exact percentiles.

Dependencies: M031 and M033 (hard) — the published figures and the third
window this figure joins are published there, and both are closed. ADR-0024
decision 3 kept the day on the request-backed queries because the aggregate
store carries sums rather than a distribution, and ADR-0030 decision 1
publishes the month from that store.
ADR-0034 decision 4 is accepted and governs the month percentile; ADR-0035
qualifies it: p50 and p99 time-to-first-token come from a fixed aggregate
histogram as estimates; a quantile in the open-ended band has no upper bound
and is published as a lower bound marked as one, and the resolution that
bounds a bounded-band figure does not bound it. The exact day stays separate,
and thirty days of request logs are not scanned. No new decision is
outstanding.

Deliverable boundary: the additive migration and the histogram the accepted
ADR specifies, the flush write, the quantile read in
`rust/src/db/repositories.rs`, the figure and its one-sentence definition in
`rust/src/server/public_site.rs`, the guards, and the documentation.

Identifier: `plans/implementation/public-deployment/043-a-percentile-over-the-thirty-day-window.md`.

Reference captures: the five screenshots of the reference guide live at
`/Users/davidbowman/projects/references/eggui`; this milestone's figure is
the percentile the request-backed day already publishes, carried over the
rollup-backed month, and the reference guide is a guide for facts and layout,
never for an interaction model.

User or operator value: a reader can see whether a model's traffic was fast
over a month and not only over a day, and an operator can see a quality
trend rather than a single day's reading.

Exit conditions: the thirty-day window publishes a percentile over the
accepted ADR's measure and quantiles, labelled with its window and its
definition; the published figure states that it is an estimate and, if read
from a bounded band, states the resolution that bounds it; if read from the
open-ended band, it is published as a lower bound marked as one and the page
says so; the day window's exact percentiles are unchanged
and the day and the month are never blended; a window whose histogram is
empty publishes no percentile and names the reason; the aggregate store's
existing counters are unchanged and the histogram is written in the flush's
own transaction; and the disclosure boundary, the read budget, the cache,
and the script-free surface are unchanged.

Deferred work: the reference guide's remaining facts, as milestone 32
records them and now points at by plan.

### Milestone 44 — The statistics documentation the caller-chosen period left stale

Class: polish

Objective: make the two documents that describe the public statistics page
describe the page as it now is. `docs/deployment.md` still says the page
publishes three fixed windows, that no window is caller-controlled, that no
projection selects a provider or a geography, and that the thirty-day view
carries no percentile; `AGENTS.md` still forbids a caller-chosen window. Both
statements were true before milestone 35 and are false now, and both contradict
`docs/api-reference.md` and `CHANGELOG.md`, which were corrected when the
feature landed.

Dependencies: M035 (hard) — closed, and the milestone whose shipped behaviour
these documents now misdescribe. ADR-0031 and ADR-0032 are accepted and stand
unamended, and ADR-0035 qualifies ADR-0032 decision 3; this pass describes
those decisions rather than making one.

Deliverable boundary: the public-statistics section of `docs/deployment.md`,
the public-statistics bullet in `AGENTS.md`, the tooling guard that keeps both
from drifting back, and the registration.

Identifier: `plans/implementation/public-deployment/044-the-statistics-documentation-the-caller-chosen-period-left-stale.md`.

User or operator value: an operator who follows the deployment guide is told
what the running instance does, and an agent that obeys `AGENTS.md` is not
forbidden from building the feature the repository already ships.

Exit conditions: both documents name the eight admitted periods, the
caller-chosen window, the provider share, the geography, and the estimated
percentile; neither says the window may not be chosen; neither contradicts the
API reference or the changelog; the new guard fails against a deliberate
violation of each rule it carries; and no published figure, route, query
parameter, stored state, or configuration leaf changed.

Deferred work: the other `docs/` pages that describe the statistics surface,
and a repository-wide statement that the operator-facing documents and the
agent instruction file agree.

### Milestone 45 — The nine closure records and their evidence

Class: polish

Objective: make the nine closure records of milestones 35 through 43
verifiable by a reader who has only the repository. Three citations name the
wrong construct, fifteen name a path the repository does not carry, two
records contradict themselves about whether the suite ran, and two use a result
and a severity outside the template's vocabulary. Their dispositions stay
`closed` and no closed scope is reopened.

Dependencies: M035 to M043 (hard) — closed, and the milestones whose records
this pass corrects. No decision record is needed: a factual correction to a
closure record is permitted, and everything else is a corrective plan under the
same subsystem.

Deliverable boundary: the nine records under `plans/closure/public-deployment/`,
the tooling guard that checks their citations and paths, and the registration.

Identifier: `plans/implementation/public-deployment/045-the-nine-closure-records-and-their-evidence.md`.

User or operator value: a closure record is a gate, and a gate a reader cannot
check is a gate that cannot be relied on. After this milestone each of the nine
records can be followed to the code, the test, and the evidence it claims.

Exit conditions: every citation in the nine records names the construct at the
cited location; every cited path is inside the repository; the two records tell
one consistent account of what ran; every result and severity cell uses a
prescribed value; milestone 38's section 10 names the open cache-staleness
finding and the milestone that owns it; the nine records keep their twelve
sections, their single status line, their absent class line, and their
`closed` dispositions; and the new guard fails against both known-bad
samples.

Deferred work: the repository-wide citation sweep over every closure record
outside this milestone's scope, whose findings are not yet known.

### Milestone 46 — The author map and the period cache identity

Class: infrastructure

Objective: make a live-reloadable change to the operator's model-to-author
mapping reach the published author share on the next request. The mapping is
classified `Live`, but the period cache's entry carries only the period and
the database, so a corrected attribution keeps publishing for up to sixty
seconds with nothing in the record saying it would.

Dependencies: M038 (hard) — closed, and the milestone that shipped the
mapping. The reload classification is already `Live` and already tested, and
this milestone keeps it. No newer decision record is required: the cache keeps
its slot structure, so ADR-0031 decision 5 stands unamended, and ADR-0032 decision 4
already states that correcting a mapping reshapes published figures, so the
milestone conforms to it rather than qualifying it. A shape that could only
reach the behaviour by widening the key would qualify ADR-0031 decision 5 and
is a stop condition rather than a workaround.

Deliverable boundary: the period cache's entry identity, the reload path's
relationship to it, the focused regression test, the tooling guard, and the
documentation.

Identifier: `plans/implementation/public-deployment/046-the-author-map-and-the-period-cache-identity.md`.

User or operator value: an operator corrects an author name, reloads, and the
public page is right on the next request rather than a minute later, and the
author share can be corrected without a restart.

Exit conditions: a changed mapping is a miss and the next read publishes the
new attribution; an unchanged mapping is still served from the cache; no
projection computed against an older mapping is served after the change,
including when a refresh completes afterwards; the cache's key, its bounded
slot count, the per-period single flight, the read budget, and the
sixty-second lifetime are unchanged; the author share's rule, the unmapped
bucket, and every other published figure are unchanged; and the new guard
fails against a deliberate violation and against a key-widening sample.

Deferred work: a repository-wide statement that every live-reloadable
configuration leaf that feeds a cached projection is part of that projection's
identity.

### Milestone 47 — The declared public model offering

Class: capability

Objective: let the operator declare, durably and in one place, which of the
models this instance serves are published to visitors, and expose that
declaration as one bounded projection. Publication today is a side effect of
the trailing-week leaderboard and catalog membership, so an operator can neither
keep an internally routed model out of the public site nor describe a newly
offered model before its first request.

Dependencies: ADR-0036 (hard) — accepted, and the record this milestone
implements. M042 (soft) — its page family stays mounted and keeps its bounded
segment rule; only the set that populates it changes when M049 lands. No other
registered plan declares M047.

Deliverable boundary: one additive migration and the offering table; one module
owning the declaration, its bound, its order, its validation, and the
published-set projection; one servable accessor on the routing side beside
`qualified_model_ids`; the console editor with its bootstrap action and its
disagreement display; a read-only CLI; the non-derivation guard; the
registration.

Identifier: `plans/implementation/public-deployment/047-the-declared-public-model-offering.md`.

User or operator value: an operator can state which models the instance offers,
and a visitor can be told the same thing; a model routed internally can stay
unpublished, and a newly offered model can be described before its first
request.

Exit conditions: an operator can declare, order, and inspect the offering from
the console and read it from the CLI; the published set is the declaration
intersected with the servable projection; an empty declaration publishes
nothing; a declared model with every pair disabled is omitted and reported; an
undeclared served model is not published; the bound refuses an over-limit write
with a typed error; `/v1/models`, discovery, admission, and routing are
unchanged; the mutation is administrator-fenced, CSRF-checked, and audited; and
a tooling guard fails against a catalog-derived eligibility.

Deferred work: the directory and the pages (M049), the facts (M048), and the
comparison (M050).

### Milestone 48 — The model fact sheet and its provenance

Class: capability

Objective: produce one projection of the facts a reader needs in order to
compare a published model — display name, author, context and output limits
with their source, known inputs, first-seen time, published price, and
benchmark rows when the store holds any — with each fact stating which kind of
fact it is, and unknown published as unknown rather than as zero.

Dependencies: M047 (hard) — a fact sheet is published for a declared model, so
the declaration exists first. ADR-0036 and ADR-0032 are accepted; M041 and
M021 are closed and own the benchmark store and the rate projection the
projection reads.

Deliverable boundary: one facts module; the fact-class vocabulary; limits
precedence and source labels; modalities derived only from facts the catalog
holds; the first-seen fact; the price join; the benchmark join bounded to the
page's or the pair's identifiers; the one-sentence definitions the pages and
the comparison share; the directory's compact list form. No new store, no new
cache, and no new fact class.

Identifier: `plans/implementation/public-deployment/048-the-model-fact-sheet-and-its-provenance.md`.

User or operator value: a reader can tell what a model is and what it costs
from its own page, and can tell a measurement from an operator decision from a
third party's claim.

Exit conditions: every fact renders with its class and its one-sentence
definition; a fact the instance does not hold renders as unknown; a zero price
and an absent price are distinct; a benchmark row renders with its attribution
and age and obeys the operator's hide flag; the author on the page equals the
author the share attributes; the list form issues a fixed number of reads
independent of the number of published models; and no account, provider,
credential, cost-to-serve, member, or request fact is published.

Deferred work: any producer for the store (M051), per-model unique users,
retention, geography, cost, and session facts, and a console preview of the
public fact sheet.

### Milestone 49 — The model directory and the pages it lists

Class: capability

Objective: make the published offering browsable — a directory at
`/site/models` listing every published model in the operator's order with a
compact fact line, and one page per published model that states its facts and
its own figures, including a model that has carried no traffic yet.

Dependencies: M047 and M048 (hard) — the published set and the fact sheet.
ADR-0036 is accepted and qualifies ADR-0033 decision 1 and the leaderboard
bound of decision 4; ADR-0033 decisions 2, 5, and 6 stay in force. M042 is
soft: the route family and its bounded segment rule stay, and the set that
populates them changes.

Deliverable boundary: the exact `/site/models` public literal and its
handler; the directory renderer with its empty state; the per-model render
path that covers a model with no traffic; the navigation entry; the sitemap
set and its bound; the read accounting. No period parameter, no pagination, and
no new store.

Identifier: `plans/implementation/public-deployment/049-the-model-directory-and-its-pages.md`.

User or operator value: a potential user can find the models the operator
offers and read each one's page, including a model nobody has called yet.

Exit conditions: the directory lists every published model in the operator's
order and states the publication rule; every published model has a page and no
unpublished model has one; a page for a model without traffic states the empty
window rather than a zero; the sitemap lists the directory, the published
pages, and the comparison only when at least two models are published; an
unpublished identifier answers with the uniform unknown-model response and is
not reflected; the directory's read count is fixed; and the profile gate, the
bounded segment rule, the read budget, the cache, the script-free policy, and
the one declared origin are unchanged.

Deferred work: a directory that renders when statistics are disabled,
pagination beyond the offering bound, and the comparison control (M050).

### Milestone 50 — A comparison the visitor may choose

Class: capability

Objective: let a visitor compare any two published models through two bounded
controls over the published vocabulary and a server-selected default, on one
script-free page at the existing `/site/models/compare` path.

Dependencies: M049 (hard) — the published set the control lists. ADR-0036 is
accepted and qualifies ADR-0033 decision 3 and ADR-0024 decision 8 for the
pair, in the shape ADR-0031 established for the period.

Deliverable boundary: the two selects and the form; the pair resolution rule
with its deterministic default; the fact rows beside the week figures already
rendered; the canonical rule; the read accounting; the tests. No period on the
comparison, no more than two models, no free text.

Identifier: `plans/implementation/public-deployment/050-a-comparison-the-visitor-may-choose.md`.

User or operator value: someone weighing two models can put them side by side
instead of accepting the pair the instance happened to choose.

Exit conditions: a visitor can choose any two published models; an absent,
unknown, repeated, or unpublished identifier renders the deterministic default
and is not reflected; the canonical and the social tags name the unfiltered
path and the sitemap lists it once; fewer than two published models answers
404; the page is script-free and carries a definition for every row; and the
read count is fixed and within the existing budget.

Deferred work: a period selector on the comparison, a comparison of more than
two models, and a ranking table.

### Milestone 51 — The model facts the instance supplies

Class: infrastructure, with an operator-visible write path

Objective: give the model-info store a producer for the facts the public pages
need and the repository never writes — benchmark observations and the
operator's per-model facts — and make the catalog refresh preserve them.
Today the store, its readers, and its renderers exist and nothing writes the
rows, so every benchmark panel is structurally empty. The milestone supplies
those facts from the operator and from the provider raw row the catalog already
persists, and adds no external fetch, no source client, and no scheduler.

Dependencies: ADR-0032 and ADR-0036 are accepted. M041 is closed and owns the
store, the projection, and the panel; M048 is soft because the fact sheet reads
whatever the store holds. No hard dependency, so the milestone can land before
or after M048 without gating it.

Deliverable boundary: one operator service over the detail object and the
override row; benchmark set and clear with the public reader's validation; the
per-model facts the console reads; the hide flag; the merge-preserving catalog
refresh; the provider projection of modalities, license, and a listing
timestamp; the truthful notice for an enabled external source; the CLI commands
and the console form. No migration, no new column, and no external source.

Identifier: `plans/implementation/public-deployment/051-the-model-facts-the-instance-supplies.md`.

User or operator value: an operator can supply the facts the pages need without
editing a database, a refresh stops destroying them, and a benchmark panel
stops being structurally empty.

Exit conditions: an operator can set, replace, and clear a benchmark row, set
per-model facts, and hide a model's sources from the CLI and the console; a
written row publishes with its attribution and age and a hidden model publishes
the empty state; a catalog refresh preserves every operator-supplied fact; a
provider row that carries modalities, a license, or a creation timestamp
publishes those facts under a catalog class and nothing is inferred; an enabled
external source produces a secret-free notice that it publishes nothing in this
build; and no external fetch, new public query, or new disclosure class is
added.

Deferred work: the external enrichment engine the deep dive describes, which
does not exist in `rust/src` and which the legacy flat plan 161 assumed; the
limits backfill defect in `repair_model_info`, whose extraction keys do not
match what the persistence path writes; and an author or release-date source.

### Milestone 52 — The reference-aligned public surface

Class: polish

Objective: bring the model directory, the model pages, the comparison, and the
public statistics page into the visual language the reference guide shows —
a way back to the index, a display title, a fact sheet whose values lead, a
metric strip, and a dated freshness stamp — without publishing a fact that is
not already published.

Dependencies: none hard. ADR-0022, ADR-0026, and ADR-0036 are accepted, and
M047 to M051 are closed, so the pages this milestone restyles exist, publish
their figures, and carry their definitions.

Deliverable boundary: the page head on the four pages; the fact tables'
label, value, class, and definition roles; the metric strip; the unknown
value; the freshness stamp; the width floors for the new tables; the reading
measure for a note; the whole column label. No figure, window, section, route,
query, palette role, font, or program.

Identifier: `plans/implementation/public-deployment/052-the-reference-aligned-public-surface.md`.

User or operator value: a reader finds the model's name, its facts, and its
figures at a glance instead of reading them out of a dense table, and the
statistics page reads as the reference's model-data page.

Exit conditions: the model page, the directory, the comparison, and the
statistics page each lead with a display title, and the model page states the
way back and the published identifier; a fact's value leads its row and its
label is a label; the metric tiles read as one strip and no published figure
wraps inside a tile; an unknown value is set apart and an unpriced model is
not published as an unknown one; the statistics page's sections are peer
cards and its freshness stamp carries the generated moment; the fact tables
scroll on a phone rather than squeezing; a note reads at the reading measure
and a column label is never split in two; and no new fact, window, route,
query, palette role, or program is added.

Deferred work: the reference guide's per-model unique users, retention, cost,
session, and geography facts, which ADR-0036 decision 10 defers, and a
per-model chart, which needs a series read the page does not make today.

### Milestone 53 — The reference-aligned charts and sections

Class: polish

Objective: draw the public statistics page and the model pages in the
reference guide's graphical language, and make the model's own daily traffic
visible as a chart.

Dependencies: none hard. ADR-0022, ADR-0026, ADR-0028, ADR-0029, and ADR-0036
are accepted, and M047 to M052 are closed, so the pages this milestone
redraws exist, publish their figures, and carry their definitions. M052's
deferred per-model chart is taken up here.

Deliverable boundary: the statistics page's dense traffic columns with the
period's labels across the top and a chip legend; the model page's own daily
area chart over a raw bar strip with the days along the bottom; the aligned
table of the same figures; the flat section treatment and the section head
on the statistics, model, directory, and comparison pages. No figure, window,
route, query, palette role, font, or program.

Identifier: `plans/implementation/public-deployment/053-the-reference-aligned-charts-and-sections.md`.

User or operator value: the statistics page and the model pages read as the
reference's data pages, so a reader sees the shape of a model's own traffic
at a glance instead of reading a table of numbers.

Exit conditions: the statistics chart draws dense columns whose labels sit
across the top of the plot on a tight vertical scale; the model page
publishes the model's own daily traffic as an area over a raw strip with the
days along the bottom and an aligned table of the same figures; a model with
no published daily row states the empty state instead of drawing an empty
chart; the four pages separate their sections with a hairline and head each
section with a title and one sentence over a dotted rule; every published
figure remains available as text; and no client program, palette role, or
published figure is added.

Deferred work: the reference guide's per-model unique users, retention, cost,
session, and geography facts, which ADR-0036 decision 10 defers, and the
guide's tile grids and watermark numerals, which this surface's type system
does not reproduce.

### Milestone 54 — The member surface is the public product

Class: polish

Objective: make the signed-in member's own pages part of the public product
rather than a doorway into the operator console.

Dependencies: none hard. ADR-0019 keeps the public surface a distinct surface
from the console, ADR-0022 and ADR-0026 give it its own type and pixel
design systems, and ADR-0028 keeps it free of a client program, so the pages
this milestone redraws have a design language to redraw them in. M017 and the
on-prem member access line are closed, so the member routes, the session
layer, and the registration surface are stable.

Deliverable boundary: the member's own pages — the sign-in page, the
overview, the account, the models, the usage, the password, the one-time
credential page, and the administrative refusal — rendered in the public
design language with the operator's brand, the projected public palette, the
public navigation, a member navigation, and a route back to the public site;
the console's default anchor colour; and the console's own member pages
regaining their navigation on a phone. No route, query, figure, stored value,
migration, or configuration leaf.

Identifier: `plans/implementation/public-deployment/054-the-member-surface-is-the-public-product.md`.

User or operator value: a member of a public instance reads the same instance
the visitor reads, under the operator's brand, and reaches their own
destinations on a phone.

Exit conditions: the sign-in page carries the brand, links back to the public
site, and offers the intake paths the instance serves; every member page
carries the public stylesheet, the projected palette, the brand, the public
navigation, a member navigation, and a route back to the site; no member page
loads a console stylesheet or carries a client program; the member navigation
is reachable at a phone width; an administrator and a closed instance keep the
console; and every member feature still works.

Deferred work: none. The milestone changes no route, query, figure, stored
value, migration, or configuration leaf.

### Milestone 55 — The member's own client configuration

Class: capability

Objective: give a member of an operator-public instance a ready-to-use client
configuration for the supported coding harnesses, rendered from the member's
own authorized models and the origin the instance declares for its public
surface.

Dependencies: none hard. ADR-0019 keeps the member surface distinct, ADR-0026
gives it a design system, and ADR-0028 keeps it free of a client program, so
the page has a design language to render in. M005, M015, M017, and M054 are
closed, so the member surface and the operator-stored site content exist. The
eleven client renderers and the declared public origin already exist, so the
milestone renders what is already implemented rather than adding a new
capability of its own.

Deliverable boundary: a narrow client-snippet context that carries the base
URL, the credential placeholder, and the member's model list; the member's
authorized model projection; two member routes that render the eleven
targets and one target; the corrected client-setup documentation topic; and
the guards that keep a member-facing configuration free of a resolved secret
and of a LAN-derived base URL. No public route, published figure, stored
value, migration, or configuration leaf.

Identifier: `plans/implementation/public-deployment/055-the-members-own-client-configuration.md`.

User or operator value: a member copies one configuration and their client
talks to this instance, without running the operator's command-line tool and
without ever pasting a key into a rendered page.

Exit conditions: every one of the eleven targets renders for a member; each
rendered configuration names the origin this instance declares for its public
surface, a model the member may call, and the environment variable the
member's key belongs in; no rendered configuration contains a resolved
secret; the operator's command-line output is byte-identical to what it was;
the documentation no longer tells a member to run the operator's command;
and a request made with a copied configuration and the member's key reaches
the instance.

Deferred work: a playground, a client installer, and a written configuration
into a member's machine. The milestone changes no route, figure, stored
value, migration, or configuration leaf.

### Milestone 56 — The member's support and service-state surfaces

Class: capability

Objective: give a member of an operator-public instance a way to reach the
operator and a way to see whether the instance is serving.

Dependencies: none hard. ADR-0019 keeps the member surface distinct,
ADR-0026 gives it a design system, and ADR-0027 already provides the
operator's own Markdown page namespace for a visitor-facing support page.
M005, M015, M017, and M054 are closed, so the operator-stored site content,
the console editor, and the member surface exist. The instance's own
service state already exists as a secret-free aggregation behind the
readiness check, so the milestone reads what is already computed.

Deliverable boundary: one operator-stored contact destination on the
`public_site_state` singleton with its console editor field; one member
route rendering the contact, the intake paths the instance serves, and an
allowlisted projection of the instance's own service state; one member
navigation destination; and the guard that keeps the page free of a provider
identifier, an upstream account name, and an account or model count. No
public route, published figure, incident store, outbound probe, or
notification.

Identifier: `plans/implementation/public-deployment/056-the-members-support-and-service-state-surfaces.md`.

User or operator value: a member whose client fails can reach the operator
and can tell whether the instance is at fault.

Exit conditions: an operator declares one contact destination from the
console and reads it back; a member reaches a page that states that contact,
the intake paths, and whether the instance is serving; the page names no
provider, no upstream account, and no request, and publishes no account or
model count; a read failure renders as a refusal and never as a healthy or
empty value; the page performs no outbound probe; the public site's routes,
pages, and figures are unchanged; and an administrator and a closed instance
keep their existing surfaces.

Deferred work: incident history, per-model availability, an
anonymous-visitor status page, a ticketing system, and any notification.
The milestone adds one stored value and one member route.

### Milestone 57 — The member's own request log

Class: capability

Objective: let a member see the requests their own credentials made, and give
a client something to quote when it asks the operator about a failed call.

Dependencies: none hard. ADR-0019 keeps the member surface distinct, ADR-0026
gives it a design system, and ADR-0032's disclosure boundary governs the
public site, which this milestone does not touch. M005, M015, M017, and
M054 are closed, so the member surface and the credential list exist. The
request attribution columns and their index are already in the schema and
already written by the request path, so the milestone reads rows that
already exist.

Deliverable boundary: a request identifier, `x-eggpool-request-id`, on every
inference response the endpoint produces; a bounded, user-scoped, ordered
read of the member's own logical requests with an explicit column list,
extending the user-scoped read that already exists; a member route rendering
the rows with the credential label joined; one member navigation
destination; and the guard that keeps the forbidden columns out. No
migration, stored value, configuration leaf, public route, or published
figure.

Identifier: `plans/implementation/public-deployment/057-the-members-own-request-log.md`.

User or operator value: a developer finds the failed call, sees which of
their own keys made it and what it cost, and quotes an identifier the
operator can find.

Exit conditions: every inference response the endpoint produces carries the
request identifier under which the call was recorded, on success and on
endpoint refusal after admission alike; the member's page lists their own
logical requests, newest first, in bounded pages; the page shows no prompt,
completion, body, client address, provider, upstream
account, upstream request identifier, or raw error text; a member never sees
another member's request; the public site publishes nothing new; and the
operator console's request surfaces are unchanged.

Deferred work: an export, a machine-readable member request endpoint, a
filter, an administrator view of a member's requests, and the ingress
country a request arrived from. The milestone writes nothing new.

### Milestone 58 — The member's client configuration corrected

Class: polish

Objective: close the two defects an audit of milestone 055 found in the
member's own client configuration: a base-URL root the member's context
derives by a different rule from the operator's, and a model chooser that
builds its query value with HTML escaping alone.

Dependencies: none hard. ADR-0019 keeps the member surface distinct and
ADR-0028 keeps it free of a client program, so the pages this milestone
touches already carry the rules they keep. M055 is closed, and this
milestone corrects the derivation and the encoding inside what that
milestone delivered without reopening any of it.

Deliverable boundary: one shared derivation of the base-URL root, used by
every context that carries one, including the member's; a member context
that derives its root from its own normalised base URL; a model chooser
whose query value is percent-encoded with the encoder the member surface
already holds; the tests that pin both; and the guard that keeps the member
path from growing a second derivation. No route, published figure, stored
value, migration, or configuration leaf, and no change to the operator's
command-line output.

Identifier: `plans/implementation/public-deployment/058-the-member-client-configuration-corrective.md`.

User or operator value: a member's client configuration and its model chooser
are correct on every instance, including one whose declared public origin
carries a path prefix, and the two paths that render a base URL can no longer
disagree about what a root is.

Exit conditions: every context that carries a base-URL root derives it
through one rule; the operator's contexts produce the values they produced
before and the operator's eleven rendered snippets stay byte-identical; the
member's root for a declared origin of `https://gateway.example/prefix/v1` is
`https://gateway.example/prefix`; the chooser's query value decodes back to
the model the member chose; the member's eleven rendered configurations are
unchanged; and the member surface stays server-rendered and script-free.

Deferred work: rendering a base-URL root on any page, removing the field
from the contexts, and any change to the operator's advertised base URL or
its LAN-derived root. The milestone changes no route, figure, stored value,
migration, or configuration leaf.

### Milestone 59 — The response request identifier corrected

Class: invariant

Objective: close the defect an audit of milestone 057 found in the response
request identifier: the response carries two names for one identifier, one of
them undocumented, and the milestone that introduced the second name was
written on a premise that was false.

Dependencies: none hard. ADR-0019 keeps the member surface distinct and
ADR-0032's disclosure boundary governs the public site, which this milestone
does not touch. M057 is closed, and this milestone corrects the ownership and
the wording of what that milestone delivered without reopening the member's
request log.

Deliverable boundary: one owner for the response identifier, so that the
member-facing `x-eggpool-request-id` and the pre-existing
`x-proxy-request-id` are written from one bounded value on every
post-admission response alike; the published documentation's statement of
which name is the member-facing one and that the two carry the same value;
the correction of the three sentences of the M057 plan that misdescribe the
code; and the tests and guard that keep the two names equal. No header is
withdrawn, and there is no migration, stored value, configuration leaf,
public route, or published figure; the request path's writes are unchanged.

Identifier: `plans/implementation/public-deployment/059-the-response-request-identifier-corrective.md`.

User or operator value: a client that reads either response header reads the
identifier its call was recorded under, whichever name it reads and whether
the call succeeded or was refused after admission.

Exit conditions: every post-admission response carries both names with equal
values; a refusal produced before the handler carries neither; the bound
applies to both; a client-supplied copy of either name neither reaches a
provider nor changes the reported value; the published documentation names
both; the M057 plan no longer claims that no response-side request
identifier header exists; and the member's request log, the public site's
figures, and the request path's writes are unchanged.

Deferred work: withdrawing the alias, which is a compatibility change and
needs an accepted decision record of its own, and the outbound
`x-request-id` hop, which the coordinator already rewrites with the
instance's own identifier.

### Milestone 60 — Public page read consolidation and conditional responses

Class: polish

Objective: every public page render takes bounded SQLite gate acquisitions
instead of six or more, stops parsing the whole catalog's JSON on every
request when the page does not use it, and lets a revalidating client receive
304 Not Modified for visitor-independent public HTML whose bytes are
unchanged — while every published byte, figure, disclosure boundary, and
security header stays the same and neither the `listed_plans` projection nor
the `public_rates` projection is cached.

Dependencies: none hard. The public-site content store, public offering
projection, model directory, comparison page, and statistics page are closed
(M047–M059); ADR-0017, ADR-0019, ADR-0024, ADR-0028, and ADR-0032 are accepted
and unchanged. The repository rule in `AGENTS.md` that the public pricing
page publishes an offer and rates, never a cached projection, is binding.

Deliverable boundary: one-acquisition composition of the site-content read
(three reads to one) and the published-models read (three reads to one);
on-demand parsing of catalog JSON only where a page uses it; fresh ETag,
`If-None-Match`, 304, and Cache-Control handling for visitor-independent
public HTML computed from the current bytes per request, with session-bearing
or member-specific responses excluded; guards and tests. No script, client
program, new route, query parameter, palette role, stored value, migration,
configuration leaf, or cache of `listed_plans`/`public_rates`.

Identifier: `plans/implementation/public-deployment/060-public-page-read-consolidation-and-validators.md`.

User or operator value: visitors and browsers revalidating an unchanged page
download no body, operator edits remain visible on the next request, and a
public instance serves the same pages with fewer serialized storage reads.

Exit conditions: focused counters show the consolidated acquisitions; a
revalidating client receives 304 only when the bytes are unchanged and a full
identical response otherwise; session-bearing responses never receive a
visitor-independent validator; pricing edits are visible on the next request;
the CSP, script-free surface, and disclosure guards pass; full matrix passes.

Deferred work: caching any stored site-content, offering, or pricing
projection (the pricing rule forbids caching the two pricing projections),
server-side response caching, shared cross-process cache, client-side
scripting (ADR-0028 keeps the surface script-free), and compression changes.

### Milestone 61 — Public surface presentation corrective

Class: polish

Objective: correct the presentation defects the browser audit found on the
public surface — a literal `{}` above the methodology, a misclassified
footer link, a wrapping comparison form, inconsistent benchmark scalars, an
ambiguous plan-limit phrase, the model page's section order, metric-strip
wrapping and orphans, inconsistent model names, undersized block links, a
tall mobile shell, and wide tables that lose row context — without changing
any published figure, window, disclosure boundary, route, query parameter,
palette derivation, script-free policy, or read bound. The milestone also
folds a code-owned presentation revision into the public `PageValidator`,
exposes `group_digits` narrowly to `crate::server`, and adds the shared
`.form-field`, `.form-stack`, and `.field-help` rules the member
surface uses.

Dependencies: none hard. Public deployment M042, M044, M049, M050, M052,
M053, M054, M058, M059, and M060 are closed; ADR-0017, ADR-0019,
ADR-0022, ADR-0023, ADR-0026, ADR-0028, ADR-0031, ADR-0033, and ADR-0036
are accepted and unchanged. Public deployment M062 is blocked on this
milestone's closure.

Deliverable boundary: correct the two methodology strings, the footer
column, the comparison form, the benchmark scalar formatter, the plan-limit
window phrase, the model section order, the metric strip, display-name
resolution, the block-link targets, the mobile shell, and wide-table row
context; add a presentation revision to `PageValidator` and a tooling guard
that derives it from the public presentation sources; add a per-theme public
palette digest test; expose `group_digits` to `crate::server`; add the
shared form-field layout rules. No script, client program, route, query
parameter, palette colour, stored value, migration, configuration leaf, or
cache of `listed_plans`/`public_rates`.

Identifier: `plans/implementation/public-deployment/061-public-surface-presentation-corrective.md`.

User or operator value: a visitor reads every public page without a stray
placeholder, a mislabeled footer link, an ambiguous cap window, or a table
that loses row context; a revalidating browser still downloads no body for
unchanged HTML, while a code-only presentation change changes the ETag on
the next request.

Exit conditions: every named defect is corrected and asserted from rendered
geometry, computed styles, and text rather than source presence; no `{}`
remains; benchmark scalars match across the three pages; display names
resolve only for published models with identifier fallback; block links
measure at least 44px; the metric strip and tables hold at 390/1280/1600/1920;
a code-only presentation change changes the validator while M060's stored-input
freshness, `304` path, and security headers hold; every bundled theme's
public palette digest and the 52-variable count are unchanged; the public
surface stays script-free; full matrix passes.

Closure: `plans/closure/public-deployment/061-status.md` (`closed`).
The public-surface presentation defects, the code-owned presentation
revision, the narrow `group_digits` exposure, the shared form-field rules,
the public palette digest pin, and the rendered and tooling guards pass;
Public deployment M064 and Public deployment M065 closed the statistics
chart labels and the member shell's classic-scrollbar gutter; browser
measurement at 390x844, 1280x800, 1600x900, and 1920x1080 records zero
page overflow, and the focused, full serial workspace, and tooling gates
pass.

Deferred work: operator console presentation (Dashboard M016), member surface
renderers (Public deployment M062), public palette derivation or output,
caching the pricing projections, server-side response caching, and
client-side scripting.

### Milestone 62 — Member surface presentation corrective

Class: polish

Objective: correct the member surface presentation defects the browser audit
found — raw ungrouped counts, microdollar labels on USD figures, a 50-row
request log whose only pager is after the table, inline password labels with
no visible length rule, and eleven always-open client configurations — by
consuming Public deployment M061's shared `group_digits` helper, metric strip,
sticky first column, form-field layout, block-link targets, and compact
shell; without changing a route, query parameter, stored value, unit, schema,
configuration leaf, member feature, or the single member/public gate.

Dependencies: hard — Public deployment M061 must close first, because it owns
the public/member stylesheet, the metric strip and odd-last rule, the sticky
column, the form-field layout, the block-link targets, the compact header/nav
spacing, and the `group_digits` exposure; M062 edits no stylesheet and
duplicates no helper. Public deployment M054, M055, M057, and M058 are
closed; ADR-0002, ADR-0004, ADR-0019, ADR-0022, ADR-0026, ADR-0028, and
ADR-0032 are accepted and unchanged.

Deliverable boundary: member renderers for grouped counts, USD labels, a
25-row request-log page with the existing cursor link above and below the
table, aligned password fields with a visible 12-character rule and
accessible help text, and an index with native `<details>` disclosures for
the eleven client configurations; focused rendered, tooling, and browser
tests; member documentation. No stylesheet edit, script, copy control, new
asset, font, palette colour, route, query, field, action, validation,
status, redirect, stored value, migration, configuration leaf, or new client
target.

Identifier: `plans/implementation/public-deployment/062-member-surface-presentation-corrective.md`.

User or operator value: a member reads every displayed count and USD figure
without guessing its magnitude, reaches the request log's next page from
either end of the table, sees the password rule before submitting, and
reaches any client configuration without scrolling past eleven open snippets.

Exit conditions: counts and tokens on all member pages are grouped with the
shared helper; no microdollar label remains while `format_microdollar_usd`
and the stored unit stay; request-log pages hold 25 rows with the cursor link
above and below and every M057 invariant intact; the password form shows the
visible rule with aligned fields, no clipped label at 390, no confirmation
field, and every M024 field/CSRF/minlength behavior unchanged; all eleven
client targets render with an index and working native disclosures and the
same snippets; zero page-level overflow at 390 on all eight member routes; no
member response carries a public validator or console stylesheet; full matrix
passes.

Closure: `plans/closure/public-deployment/062-status.md` (`closed`).
The member counts, USD labels, 25-row request log with the same cursor link
above and below the table, visible 12-character password rule, and eleven
client-configuration disclosures pass; browser measurement at 390x844 and
1280x800 on all eight member routes for both members records zero page
overflow, and the focused, full serial workspace, and tooling gates pass.

Deferred work: public stylesheet and public renderer changes (Public
deployment M061), operator console presentation (Dashboard M016), upstream
request-log filtering or sorting, scripted controls or copy buttons, and new
client targets.

### Milestone 63 — Security-event payment-code schema corrective

Class: invariant

Objective: close the paired-schema gap the payment boundary exposed. The
inbound credit route records `payment_grant_rejected` with principal
`operator_service`, but the SQLite v88 `security_events` CHECK vocabularies and
the frozen v87 PostgreSQL baseline's CHECK constraints admit neither, so the
bounded flush fails and no event persists. Add paired SQLite migration v88
and generated PostgreSQL migration v89 without rewriting history.

Dependencies: none hard. Public production M011's route evidence exposed the
gap; ADR-0042 is accepted and ADR-0014/ADR-0015 stand unamended. Public
deployment M006 and M007 and the security-hardening event store are closed.

Deliverable boundary: SQLite v88 table rebuild and checksums entry; generated
PostgreSQL v89 CHECK replacement and checksums entry; frozen v87 baseline
CHECK overrides plus the incremental renderer; schema manifest v88, runtime
manifest, migration inventories and tests, tooling guards, route payment
evidence, and documentation. No new event code, principal kind, column,
table, index, trigger, route, field, configuration leaf, or dependency.

Identifier: `plans/implementation/public-deployment/063-security-event-payment-codes-schema-corrective.md`.

User or operator value: a refused operator credential on the credit route
leaves the durable security-event row the audit view expects on both SQLite
and PostgreSQL, instead of failing the flush and dropping the batch.

Exit conditions: both CHECK vocabularies admit the two values; SQLite v88 and
PostgreSQL v89 preserve rows, ids, and indexes and 087/088 are byte-identical;
manifest v88 validates the live SQLite schema and the PostgreSQL head is 89
with matching checksums; the route test persists two rejected events;
focused, tooling, and full matrix gates pass; PostgreSQL live migration
results are recorded truthfully as not run where no service exists.

Deferred work: live PostgreSQL migration execution where no service is
available; any new event code, principal kind, schema object, or payment
behavior.

### Milestone 64 — Public statistics model-label corrective

Class: polish

Objective: apply the existing `published_model_label` resolver to the public
statistics daily-traffic chart series so the aligned table's column headers,
the chart legend's names, the bucket tooltip lines, and the bucket aria-label
descriptions read the display name for an already-published model and the
identifier otherwise, matching the leaderboard, *By model* table, model
directory, model page, comparison page, and pricing rates — without changing
any figure, window, methodology sentence, disclosure boundary, offering,
route, query, palette colour, stylesheet, script, asset, or schema.

Dependencies: none hard. Public deployment M061 is implemented and supplied
the shared resolver and published-offering projection; its closure waits on
this corrective, so M061 stays implemented until this milestone closes.
M012 is closure-only and records the finding instead of editing the public
renderer during its sweep. ADR-0019, ADR-0029, ADR-0036, ADR-0022, and the
other accepted public-surface decisions remain unchanged.

Deliverable boundary: thread the already-loaded `Option<&PublishedModels>`
through `render_period_traffic` and the chart helpers, use
`published_model_label` only in the aligned-table column headers, legend
names, tooltip lines, and bucket aria-label descriptions, and keep raw model
identifiers for series matching, segment classes, and ordering. Add focused
tests for a display name, a published model with no display name, and a
non-published identifier; update `PUBLIC_PRESENTATION_REVISION` and the
tooling digest; update the display-name bullet in
`architecture/deep-dive-dashboard.md`. No public stylesheet, palette,
52-variable vocabulary, asset manifest, route, query parameter, stored data,
migration, configuration leaf, or dependency changes.

Identifier: `plans/implementation/public-deployment/064-public-statistics-model-label-corrective.md`.

User or operator value: a reader of the public statistics page sees one
consistent model name in the daily chart's aligned table, legend, tooltip, and
spoken description for every model whose offering is published, while an
unpublished identifier still shows its identifier and never reveals a hidden
mapping.

Exit conditions: every published model with a display name reads that display
name in the aligned table column headers, legend, tooltip lines, and bucket
aria-label descriptions; a published model without a display name and a
non-published identifier both read the identifier; every figure, caption,
window, methodology sentence, chart geometry, series order, segment class,
and disclosure boundary is unchanged; `PUBLIC_PRESENTATION_REVISION` matches
the tooling digest and the unchanged-revision `304` and code-change `200`
behaviour holds; the focused statistics, public-surface, and tooling guards
pass; browser measurement at 390x844 and 1280x800 records the resolved labels
and zero page overflow; the public palette digest, 52-variable vocabulary,
stylesheets, manifest, routes, queries, and stored data are unchanged.

Closure: `plans/closure/public-deployment/064-status.md` (`closed`).
The statistics daily-chart aligned-table headers, legend names, tooltip
lines, and bucket aria-label descriptions now use `published_model_label`
for the published offering while non-published identifiers keep their
identifier; the focused fixture, public-surface targets, tooling guards, and
390x844 and 1280x800 browser measurements pass.

Deferred work: any chart behaviour, figure, window, methodology, disclosure,
route, query, or storage change, and any public stylesheet, palette, font,
script, or third-party asset change.

### Milestone 65 — Member-shell scroll-gutter corrective

Class: polish

Objective: keep the member-shell navigation horizontally scrollable and its
destinations at least 44px high while preventing a classic scrollbar gutter from
adding 48px to the header-plus-navigation height at 390x844, so the measured
shell stays within the 220px bound of M061 on both overlay-scrollbar and
classic-scrollbar hosts.

Dependencies: none hard. Public deployment M061 is implemented and supplied the
compact shell, shared `.site-nav` rule, 44px link height, and 220px acceptance
criterion; its closure waits on this corrective. M062 waits on M061. M012 is
closure-only and records the finding instead of editing the public stylesheet
during its sweep. ADR-0019, ADR-0022, and ADR-0026 remain unchanged.

Deliverable boundary: add `scrollbar-width:thin` to the base `.site-nav` rule,
keep `overflow-x:auto` and every destination unchanged, update
`PUBLIC_PRESENTATION_REVISION`, extend the member-surface tooling guard, and
record current browser geometry at 390x844, 1280x800, 1600x900, and 1920x1080.
No navigation destination, 44px target, public content, figure, window, route,
query, palette, asset, script, stored value, schema, migration, configuration
leaf, or dependency changes.

Identifier: `plans/implementation/public-deployment/065-member-shell-scroll-gutter-corrective.md`.

User or operator value: a member on a host that draws classic scrollbars gets
the compact shell M061 promised, can still reach every destination, and reads
the page without a 10px shortfall in the first 844px.

Exit conditions: the member landing at 390x844 measures no more than 220px for
the header plus both navigation rows and still scrolls horizontally; every
destination remains at least 44px high; public and member routes keep zero page
overflow at all four measured viewports; the tooling guard passes and fails on a
deliberate removal; `PUBLIC_PRESENTATION_REVISION` matches the digest; M060's
validator and 304 behavior, the 52-variable public palette, and all assets stay
unchanged.

Closure: `plans/closure/public-deployment/065-status.md` (`closed`).
`.site-nav` now carries `scrollbar-width:thin` beside `overflow-x:auto`; the
member shell measures 217.03px at 390x844 (inside the 220px bound) with both
rows scrollable and every destination 44px high, and all measured public and
member routes keep zero page overflow.

Deferred work: any change to navigation destinations, labels, routes, 44px
targets, public/member content, figures, windows, queries, stored data, schema,
migration, configuration, dependency, script, font, third-party asset, or palette
colour.


### Milestone 66 — Model-info refresh lifecycle, configuration, and console truthfulness corrective

Class: infrastructure

Objective: wire bounded local provider-catalog model-info materialization and
configured-alias seeding into the existing startup catalog refresh path and the
generation-leased `catalog_refresh` callback, using the existing enable,
startup, TTL, and per-cycle bounds; make status, sparse, and next-refresh values
truthful; honor `--provider-catalog-only`; retire three unconsumed
`[model_info]` keys with one-release tolerance; and align console, templates,
architecture, and operator docs with the local-only lifecycle.

Dependencies: none hard. Corrective over Public deployment M051 (with M048),
whose accepted operator supply, merge, and external-source notice remain as
written; this milestone is implemented and closed and coordinated shared doc
regions with M067, M068, and M069. External fetchers stay deferred under ADR-0036.

Deliverable boundary: one shared bounded lifecycle helper on the existing
startup and catalog refresh paths; due/missing selection capped by
`max_models_per_cycle`; truthful status/sparse/next-refresh with the configured
TTLs and provider-catalog floor; runtime `--provider-catalog-only`; one-release
retired-key tolerance, notices, and reload/fixture cleanup; truthful console
empty, missing-row, status, and next-refresh presentation; corrected templates,
configuration, architecture, and operator documentation; focused/tooling
regression guards. No external fetch, new scheduler or task, schema/migration,
new configuration leaf, public route or fact, offering, `/v1/models`, or public
palette/asset/script change.

Identifier: `plans/implementation/public-deployment/066-model-info-refresh-lifecycle-and-console-truthfulness-corrective.md`.

User or operator value: an instance materializes its local model-info rows and
aliases without manual CLI work, refreshes only due rows within a configured
bound, tells the operator what is disabled, pending, stale, or scheduled, and
documents configuration and lifecycle truthfully.

Exit conditions: startup and leased catalog refresh materialize only eligible
missing/due rows up to the cap and seed aliases; disabled/source-disabled/
startup-disabled and zero-cadence paths behave as documented without failing
startup or catalog refresh; status/sparse/next-refresh follow configured TTLs
with truthful stale and preserved conflict/manual states; flagged refresh is
provider-catalog-only and unflagged full refresh is unaffected by automatic
gates; retired keys load ignored for the tolerance release, are omitted and
reported once, and field counts/fixtures match observed values; console and
docs have no false lifecycle/source claim; focused, guard, full serial, and
documentation checks pass.

Closure: `plans/closure/public-deployment/066-status.md` (`closed`). The
shared local provider-catalog lifecycle runs at startup and in the
generation-leased `catalog_refresh` callback within `max_models_per_cycle`,
computes truthful status/TTL/next-refresh values with the provider-catalog
floor, honors `--provider-catalog-only`, retires the three unconsumed keys under
the documented 0.9.1 tolerance, and aligns the console, templates, architecture,
and operator docs; focused, full serial, Clippy both profiles, no-default,
tooling, and documentation gates pass.

Deferred work: external metadata/benchmark fetchers (need their own ADR),
standalone model-info scheduler, schema or status-vocabulary changes, public
fact/provenance fixes (M067), member list metadata (M068), CLI reference/help
truthfulness (M069), and the `repair_model_info` limits backfill defect.

### Milestone 67 — Operator model-fact publication and provenance corrective

Class: capability

Objective: make operator-supplied display names and fact provenance truthful
on the public fact sheet and every published label under one precedence
(routing-policy overlay > stored model-info override > configured model-info
override > catalog row), show existing fact sources, correct effective limit
source bookkeeping through catalog parsing/merge/overrides and public mapping,
and make the admin facts form reachable and truthfully prefilled/copied for an
existing catalog model without a canonical row.

Dependencies: none hard. Corrective over Public deployment M048, M049, and
M051, whose nine fact definitions, five classes, offering boundary, and
operator supply remain as written. ADR-0036 is accepted; soft coordination is
with M066 local materialization and M068 shared display-name reuse.

Deliverable boundary: shared display-name resolver and bounded stored/configured
operator-name read inside the existing single public acquisition; `Fact.source`
rendering on the public fact sheet; deterministic effective-limit source
selection and complete `limit_source` mapping; catalog-cache/refresh provenance
fixes; admin facts-form reachability/prefill and truthful copy without changing
its fence, POST fields, validation, or audit; focused, end-to-end, tooling, and
digest evidence. No new fact key/class/definition, schema/migration, config
leaf, route, query, per-model read, palette/asset/script, or external fetch.

Identifier: `plans/implementation/public-deployment/067-operator-model-fact-publication-and-provenance-corrective.md`.

User or operator value: an operator can supply a model's name from CLI or
console and see it used consistently on the public model pages, and a reader
can see where each published fact and limit came from instead of an unrendered
source or a blanket conservative/unknown label.

Exit conditions: operator display names resolve under the documented precedence
only for published models with the existing operator class; every non-empty
fact source renders visibly and escaped on the fact sheet without changing the
nine keys/five classes; effective limits carry the actual supplier through
parsing, deterministic multi-provider minimum merge, and overrides; an admin
can open/prefill/save the facts form for a known catalog model with no canonical
row while read-only dashboards show no form and unknown models are refused;
copy states public vs metadata fields, blank-unchanged, all-source hiding with
retained/republishable rows, and publication-not-access; focused, public,
dashboard, tooling, digest, and full serial checks pass.

Closure: `plans/closure/public-deployment/067-status.md` (`closed`). The
shared display-name precedence publishes operator names for published models
with the existing operator class across every public label, non-empty fact
sources render visibly and escaped, effective limit provenance names its
supplier through parse/merge/override, and the console facts form is reachable,
prefilled, and truthful for a known catalog model without a canonical row;
focused, full serial, Clippy both profiles, no-default, tooling, digest, and
documentation gates pass.

Deferred work: new public facts/classes, new metadata fields or fetchers,
model-info lifecycle/config changes (M066), member model-list presentation
(M068), CLI docs/help (M069), `repair_model_info`, and any schema or offering
change.

### Milestone 68 — Model discovery and member metadata truthfulness corrective

Class: capability

Objective: keep `/v1/models` exactly the standard four-field authorized
discovery response and make its documentation truthful, while the member
`/my-account/models` page shows an authorized model's published display name
and distinct identifier and links to its public model page only when the model
is published and the public surface is mounted; non-published models stay
identifier-only and a projection failure falls back identifiers-only.

Dependencies: none hard. Corrective over Public deployment M047, M048, M051,
M054, and M055, whose standard discovery contract, offering boundary, and
member script-free surface remain as written; ADR-0036, ADR-0033, and ADR-0032
are accepted. Soft coordination with M067's shared display-name resolver and
M066/M069 shared documentation regions.

Deliverable boundary: exact `/v1/models` field-set tests and corrected
`docs/api-reference.md`, `docs/thinking.md`, `docs/model-limits.md`,
`docs/configuration.md`, and `docs/providers.md`; a narrow bounded
published-member projection helper over the existing offering/catalog read
(no per-model/benchmark query, one acquisition, percent-encoded link); one
shared entry builder for member and admin branches; member/admin HTML tests;
discovery-doc tooling guard with deliberate-revert proof; presentation digest
if hashed sources change. No `/v1/models` production shape change, new
route/JSON/cache/query/storage/schema/config leaf, or script/palette/asset
change.

Identifier: `plans/implementation/public-deployment/068-model-discovery-and-member-metadata-truthfulness-corrective.md`.

User or operator value: a member sees the same published model name the public
site uses and can open its public model page when the operator publishes it,
while API clients continue to receive the standard OpenAI model list and
operators stop reading documentation for fields that do not exist.

Exit conditions: every authorized `/v1/models` entry has exactly `id`, `object`,
`owned_by`, and `name` with no extension fields and rich metadata stays on the
authenticated integration profile; all five docs are corrected and guarded;
published authorized models show the shared display label, distinct identifier,
and encoded link only on a mounted public surface; non-published authorized
models show identifier only with no link/facts; unauthorized models are absent;
projection failure falls back to identifiers; shared entry builder keeps admin
and member lists consistent; script-free/CSP and fixed-query bounds hold;
focused, full serial, tooling, and digest checks pass.

Closure: `plans/closure/public-deployment/068-status.md` (`closed`).
`/v1/models` remains exactly the four standard fields and its false
documentation is corrected and guarded; the member and admin model lists share
one entry builder over a bounded published-member projection that shows the
published display name, distinct identifier, and encoded public link only for
authorized published models on a mounted public surface, with identifier-only
fallback; focused, full serial, Clippy both profiles, no-default, tooling, and
documentation gates pass.

Deferred work: `/v1/models` extension metadata, public facts/offering changes,
new member routes or client scripts, CLI command truthfulness (M069), model-info
lifecycle/config truthfulness (M066), and fact publication/provenance (M067).

### Milestone 69 — Model-info CLI and operator documentation truthfulness corrective

Class: polish

Objective: make the CLI reference, the deployment Model information command
block, architecture operator-path list, and clap help text match the actual
`modelinfo` parser and handler semantics exactly, including all-source
per-model hiding with retained rows, required fields, clear selector behavior,
and status vocabulary; pin the agreement with an executable docs-to-parser
drift test and tooling guard.

Dependencies: none hard. Corrective over Public deployment M051 and its closure;
the commands, flags, validation, and behavior stay as written. Soft coordination
with M066 for `--provider-catalog-only` runtime behavior and with
M066/M067/M068 for shared documentation regions.

Deliverable boundary: corrected `docs/cli-reference.md`, `docs/deployment.md`
Model information CLI block/hide paragraph, and
`architecture/deep-dive-model-info.md` operator-paths list; truthful clap
help/doc comments with no option or command change; new Rust
`modelinfo_cli_docs` drift test parsing documented commands with the real
parser and rejecting old positional/hide forms; tooling guard rejecting stale
per-source/external claims with deliberate-revert proof. No CLI syntax, option,
output, exit-code, handler, schema/migration/config, external fetch, or frozen
CLI matrix change; `--provider-catalog-only` implementation remains M066's.

Identifier: `plans/implementation/public-deployment/069-model-info-cli-and-operator-documentation-truthfulness-corrective.md`.

User or operator value: an operator can copy a documented command and have it
work as printed, understands that hiding benchmarks applies to every source for
one model and is reversible without deleting rows, and gets truthful help text.

Exit conditions: every documented `eggpool modelinfo` invocation parses to the
intended command and old forms fail; docs state exact required/optional flags,
all-source hide/retain/republish, fact-set requirements/blank behavior, clear
pair/all/error semantics, valid statuses, audit and row bounds, and no external
or per-source claim; architecture lists the full operator command set and
console form; clap help is truthful with no parser change; tooling guard and
frozen matrix checks pass; `--provider-catalog-only` wording is not false
before M066; focused, full serial, Clippy, no-default, tooling, and docs checks
pass as recorded.

Closure: `plans/closure/public-deployment/069-status.md` (`closed`). The CLI
reference, deployment command block, architecture operator paths, and clap help
match the implemented `eggpool modelinfo` parser and semantics, with a
docs-to-parser drift test and tooling guard that fail on obsolete forms; the
frozen CLI matrix and parser behavior are unchanged; focused, full serial,
Clippy both profiles, no-default, tooling, and documentation gates pass.

Deferred work: any CLI command/flag/behavior change, implementing
`--provider-catalog-only` (M066), new status values or commands, external
fetchers, model-info lifecycle/config (M066), fact publication/provenance
(M067), and member discovery presentation (M068).

## 8. Cross-cutting requirements

**Storage and migration.** Append-only migrations only; `0059`/`0062` CHECK
vocabularies change by table rebuild following `0068`, and migration `0088`
rebuilds `security_events` for the payment-boundary vocabulary following the
`0073` pattern. Every new migration needs its checksums entry. No edit to
v1–v69 or the frozen PostgreSQL 087/088 history.

**Protocol and compatibility.** Public `FiniteRequest`/`CompactAdmittedRequest`
shapes and the `/v1/models` response are unchanged. Inference surfaces stay as
they are; a public profile changes who may call them, not what they are.

**Security and auth.** Unauthenticated surfaces arrive with per-IP budgets,
bounded state, and no credential in diagnostics. Every intake credential is
stored as a selector and a digest, is single use, expiring, and revocable, and is
bound to the address it was issued for; accepting an invitation issues no session
and creates only a member. Admin authority is unchanged.
Session and CSRF behaviour for existing paths is untouched. Rate limiting for
unauthenticated paths must be bounded in memory and fail closed at capacity.

**Concurrency, cancellation, recovery.** New reservations join the existing
one-settlement rule: a retry extends the logical hold, a cancellation releases
the slot, and restart reconciliation converges to zero pending requests and
reservations. No new writer, no second gate.

**Observability.** Profile, plan, and settlement facts are visible to the
operator without exposing credentials or payment identifiers. Diagnostics stay
secret-free per invariant 8.

**Performance.** §5's gate holds. A public profile does not by itself justify
architectural change; measurement decides.

**Docs and ops.** Every profile needs enable, verify, and revert instructions,
including what the operator owns at the edge.

## 9. Verification strategy

Subsystem integration through the existing Rust targets plus new focused ones;
property tests for window arithmetic (anchor boundaries, straddling requests,
DST-free UTC handling); contention and cancellation tests synchronized on an
observable fixture boundary, never on sleeps; restart/recovery convergence for
pending registrations, settlements, and reservations; migration tests including
interrupt and re-run; negative security tests for unauthenticated surfaces,
token replay, and cross-plan access; end-to-end evidence per profile with the
operator surface exercised. Rust suites run serial (`--test-threads=1`;
focused-target index in the development skill). Scale claims cite
`scripts/qualification_sbc.py` output under a named profile.

## 10. Risks and decision points

- **Billing endpoint and ledger contract.** ADR-0014 (accepted) fixes the
  endpoint contract, the settlement record, the bearer authentication model,
  the settlement-id idempotency key, one-way reconciliation with a stored
  receiver reference, the retry and terminal-failure rules, and the rule that
  an unreachable endpoint never reaches a request. The operator-set per-token
  upstream cost, explicit free paths, and metered charging from that cost are
  decided, at the revision the request was admitted under; the plan's price
  metadata is never the amount owed. Delivery is a push to an
  operator-configured endpoint, so the decision names no provider. With the
  record accepted, M007 is planned and ready.
- **Email delivery.** Resolved by explicit direction: no decision record, no
  hardcoded provider, and standard SMTP over operator configuration.
  Verification is optional through an admin setting, and the same link
  machinery serves resend and password recovery. An installation with no mail
  server still runs registration when verification is off, and when it is on
  a delivery failure is reported to the registrant rather than silently
  dropping the account. Invitations require a working `[email]` section by
  contrast, because an invitation that cannot be mailed is a dead end the
  visitor never sees; the failure is reported to the administrator and no
  undelivered row is kept.
- **Free is an explicit zero.** A model with no complete price is not free. Under
  allowance accounting it refuses with its own outcome rather than admitting at a
  zero hold, because a missing price is an operator omission and a zero price is
  an operator decision. The admission split reads the stored fact and nothing
  else.
- **Paying more by mistake.** A member can invert the spend order and pay the
  API price while a discounted grant sits unused. Mitigation: a server-enforced
  acknowledgement, a visible warning, a bounded default duration, and an expiry
  that returns the default with no task to fail.
- **One pool, visible queueing.** During a burst, a plan-funded request can wait
  behind prepaid-funded work. That is the intended protection of one upstream
  budget, and it must be documented rather than discovered.
- **Prediction boundary.** The minute and second rate buckets can be charged at
  the predicted ceiling for one request around a funding boundary. Money and
  concurrency stay exact, and a secret-free counter makes the case observable.
- **An invitation is a bearer credential in an inbox.** It is delivered by mail,
  so it can be forwarded or read from a compromised mailbox. Mitigation: single
  use, a bounded lifetime, an address-bound acceptance that cannot be redirected,
  the same sessionless CSRF and per-peer throttle as the other public writes, and
  an indistinguishable refusal that reveals nothing about whether a token
  existed.
- **Public-surface threat model.** Registration, sign-in, and password reset on
  an internet-facing surface need a security review before M006, not after.
- **Unauthenticated rate limiting.** The current limiter keys on an
  authenticated principal. A public profile needs a per-IP budget with bounded
  memory; the existing 2,048-bucket login throttle is a starting point, not a
  design.
- **Window anchoring semantics.** "Session-anchored five hours" and "weekly at
  a stable account reset" are provider conventions. The ADR-0013 amendment
  authorises the periods; the exact anchor rule needs to be pinned in M002 and
  documented, because a rolling five-hour window and a session-anchored one
  produce different remaining-quota answers.
- **Scale.** The measured envelope covers 16 concurrent streams. A paid profile
  with a concurrency guarantee needs evidence first.
- **Payment-instrument adjacency.** Even refusing to store instruments, a
  billing integration may receive them. The design must state where they are
  handled and that they never reach EggPool storage.
- **Margin on a granted quota.** A plan grant is list-equivalent usage while
  the tariff is wholesale cost, so a multiplier above the list-to-wholesale
  ratio loses money on every token. ADR-0015 decision 3 requires the grant to
  be shown against tariff cost before a plan is sold; it does not make the
  comparison automatic.
- **Resolved: the ledger and the payment boundary.** ADR-0015 (accepted) fixes
  the buckets, the spend order, the grant, the three payment interfaces, and
  the rule that the processor's credential stays with the operator's billing
  service. M009 is implemented and closed through
  `plans/closure/public-deployment/009-status.md`, so the ledger exists, and
  M010's three interfaces are implemented against that record. They are
  unqualified, so a balance is credited only by an authenticated operator
  confirmation and no operator has confirmed one yet.
- **Publication is not admission.** An operator can publish a model a
  user is not entitled to call, and can route a model internally without
  publishing it. The console states the first, the directory states the second,
  and no refusal path reads the offering, so a publication mistake can never
  become an outage.
- **The fact supply is operator-entered.** Benchmark rows and per-model facts
  come from the operator until an external engine exists; the configuration's
  external model-info sources are inert and say so at startup. A page must
  never present an absent score as a zero, and the directory must not imply a
  benchmark the instance does not hold.

## 11. Completion definition

The roadmap closes when: `local` is provably unchanged with every optional
profile disabled; each shipped profile has documented prerequisites, a
fail-closed startup check, and a measured envelope; attestation is enforced;
plans and windows are qualified end to end; a charge traces to a settlement
record and never to an estimate; every balance movement traces to a posting
with a source, and a settled debit equals its settlement amount; and no
invariant in §2 regressed.

## 12. Milestone status

| Milestone | Status | Implementation plan | Closure record | Blockers |
|---|---|---|---|---|
| 1 | closed | `plans/implementation/public-deployment/001-deployment-profile-selection-and-fail-closed-prerequisites.md` | `plans/closure/public-deployment/001-status.md` | — |
| 2 | closed | `plans/implementation/public-deployment/002-downstream-limit-windows-session-week-month.md` | `plans/closure/public-deployment/002-status.md` | — |
| 3 | closed | `plans/implementation/public-deployment/003-plans-as-durable-policy-bundles.md` | `plans/closure/public-deployment/003-status.md` | — |
| 4 | closed | `plans/implementation/public-deployment/004-upstream-redistribution-attestation-and-profile-eligibility.md` | `plans/closure/public-deployment/004-status.md` | — |
| 5 | closed | `plans/implementation/public-deployment/005-public-site-surface-and-operator-customization.md` | `plans/closure/public-deployment/005-status.md` | — |
| 6 | closed | `plans/implementation/public-deployment/006-self-service-registration-with-verification.md` | `plans/closure/public-deployment/006-status.md` | — |
| 7 | closed | `plans/implementation/public-deployment/007-billing-metering-and-settlement-boundary.md` | `plans/closure/public-deployment/007-status.md` | — |
| 8 | blocked | `plans/implementation/public-deployment/008-public-profile-scale-qualification.md` | `plans/closure/public-deployment/008-status.md` | Operational: representative hardware. The measured envelope covers at most 16 concurrent streams; package D was not run on this macOS host. |
| 9 | closed | `plans/implementation/public-deployment/009-prepaid-allowance-ledger-and-admission-debit.md` | `plans/closure/public-deployment/009-status.md` | — |
| 10 | conditionally closed | `plans/implementation/public-deployment/010-operator-payment-boundary-and-auto-top-up.md` | `plans/closure/public-deployment/010-status.md` | Interface: the operator's billing service. The implementation is in place and the closure is conditional: a real operator-side run must verify checkout acceptance and expiry, the authenticated credit confirmation with its replay and conflict legs, and a consented top-up delivery. |
| 11 | closed | `plans/implementation/public-deployment/011-free-model-admission.md` | `plans/closure/public-deployment/011-status.md` | None. Hard dependencies M007 and M009 are closed. Implemented and closed at baseline `4d7c41dc`; the closure is `closed`. |
| 12 | closed | `plans/implementation/public-deployment/012-member-rate-tiers.md` | `plans/closure/public-deployment/012-status.md` | None. Hard dependency M003 is closed; M011 is soft. Implemented and closed at baseline `4d7c41dc`; the closure is `closed`. |
| 13 | closed | `plans/implementation/public-deployment/013-invitation-provisioning.md` | `plans/closure/public-deployment/013-status.md` | None. Hard dependencies M001, M005, and M006 are closed. Implemented and closed at baseline `4d7c41dc`; the closure is `closed`. |
| 14 | closed | `plans/implementation/public-deployment/014-funding-source-rate-tiers.md` | `plans/closure/public-deployment/014-status.md` | None. M012 is closed and ADR-0016 is accepted, so no dependency or decision blocks it. Implemented and closed at baseline `4d7c41dc`; the closure is `closed`. |
| 15 | closed | `plans/implementation/public-deployment/015-console-editable-public-site-and-public-stats.md` | `plans/closure/public-deployment/015-status.md` | None. Hard dependencies M003, M005, and M006 are closed and ADR-0017 is accepted; M011 and M013 are soft. Implemented and closed at baseline `941b5403`; the closure is `closed`. |
| 16 | closed | `plans/implementation/public-deployment/016-public-front-door-for-operator-public-instances.md` | `plans/closure/public-deployment/016-status.md` | None. Hard dependency M005 is closed and ADR-0018 is accepted; M015 is soft. Implemented and closed at baseline `941b5403`; the closure is `closed`. |
| 17 | closed | `plans/implementation/public-deployment/017-public-information-experience.md` | `plans/closure/public-deployment/017-status.md` | None. Hard dependency M005 is closed and ADR-0019 is accepted; M015 and M016 are soft. Implemented and closed at baseline `941b5403`; the closure is `closed`. |
| 18 | closed | `plans/implementation/public-deployment/018-public-surface-adopts-the-console-theme.md` | `plans/closure/public-deployment/018-status.md` | None. Hard dependencies M005 and M017 are closed and ADR-0020 is accepted; M015 and M016 are soft. Implemented and closed at baseline `abbc3966`; the closure is `closed`. |
| 19 | closed | `plans/implementation/public-deployment/019-operator-settable-public-appearance-and-developer-grade-public-site.md` | `plans/closure/public-deployment/019-status.md` | None. Hard dependencies M005, M017, and M018 are closed and ADR-0021 is accepted; M015 and M016 are soft. Implemented and closed at baseline `abbc3966`; the closure is `closed`. |
| 20 | closed | `plans/implementation/public-deployment/020-public-surface-default-palette-type-system-and-reading-rhythm.md` | `plans/closure/public-deployment/020-status.md` | None. Hard dependency M019 is closed and ADR-0022 is accepted; M017, M015, and M016 are soft. Implemented and closed at baseline `abbc3966`; the closure is `closed`. |
| 21 | closed | `plans/implementation/public-deployment/021-console-plan-authoring-and-public-pricing.md` | `plans/closure/public-deployment/021-status.md` | None. Hard dependencies M003, M005, and M015 are closed and ADR-0023 is accepted; M007 and M009 are soft. Implemented and closed at baseline `d2559775`; the closure is `closed`. |
| 22 | closed | `plans/implementation/public-deployment/022-rollup-week-and-request-day-on-the-public-statistics-page.md` | `plans/closure/public-deployment/022-status.md` | None. Hard dependencies M015 and M017 are closed and ADR-0024 is accepted; M020 is soft. Implemented and closed at baseline `d2559775`; the closure is `closed`. |
| 23 | closed | `plans/implementation/public-deployment/023-discovery-metadata-and-instance-aware-surface.md` | `plans/closure/public-deployment/023-status.md` | None. Hard dependencies M005 and M017 are closed and ADR-0025 is accepted; M019 and M020 are soft. Implemented and closed at baseline `d2559775`; the closure is `closed`. |
| 24 | closed | `plans/implementation/public-deployment/024-public-statistics-when-the-window-is-empty.md` | `plans/closure/public-deployment/024-status.md` | None. Hard dependencies M015 and M022 are closed; ADR-0017 and ADR-0024 are accepted and unchanged. Implemented and closed at baseline `4d7c41dc`; the closure is `closed` after the live empty-window body and the before/after warning counts were captured. |
| 25 | closed | `plans/implementation/public-deployment/025-metering-a-member-on-an-operator-public-instance.md` | `plans/closure/public-deployment/025-status.md` | None. Hard dependencies M001, M005, M006, and M015 are closed and M012 and M014 are closed; ADR-0016 is accepted. Implemented and closed at baseline `4d7c41dc`; the closure is `closed` after a live operator-public startup capture showed the secret-free default-tier notice with its three numeric fields. |
| 26 | closed | `plans/implementation/public-deployment/026-mobile-legibility-of-the-public-surface.md` | `plans/closure/public-deployment/026-status.md` | None. Hard dependencies M017, M019, M020, and M023 are closed; ADR-0019, ADR-0021, and ADR-0022 are accepted. Implemented and closed at baseline `4d7c41dc`; the closure is `closed` after the 320/360/390 re-measurement reported zero block-level targets under 44px and zero document overflow on all twelve routes, with the desktop composition unchanged. |
| 27 | closed | `plans/implementation/public-deployment/027-operator-public-startup-truth-for-ingress-and-origin.md` | `plans/closure/public-deployment/027-status.md` | None. Hard dependencies M001, M005, M017, and M023 are closed; ADR-0013 and ADR-0025 are accepted. Implemented and closed at baseline `4d7c41dc`; the closure is `closed` after the deployment, firewall, upgrading, and changelog deltas were applied and the full matrix was run. |
| 28 | closed | `plans/implementation/public-deployment/028-precision-public-surface-and-operator-markdown-pages.md` | `plans/closure/public-deployment/028-status.md` | None. Hard dependencies M005, M015, M017, M019, M020, M023, and M026 are closed; ADR-0026 and ADR-0027 are accepted. Implemented and closed at baseline `6198e55c`; the closure is `closed` after the precision design system, the operator Markdown page store, the bounded `/site/pages/{slug}` namespace, and the console editor with its server-rendered preview landed with the guards revised against ADR-0026 and ADR-0027. |
| 29 | closed | `plans/implementation/public-deployment/029-interactive-public-statistics-without-script.md` | `plans/closure/public-deployment/029-status.md` | None. Hard dependencies M015, M017, M022, and M028 are closed; ADR-0028 is accepted. Implemented and closed at baseline `9c59ca5e`; the closure is `closed` after the metric control, the per-bucket tooltip, the chart-aligned table, the per-model share bars, and the cross-highlight landed as markup and a stylesheet, with the evidence pass having found and fixed the cross-highlight's inert selector. |
| 30 | closed | `plans/implementation/public-deployment/030-corrective-public-statistics-interaction.md` | `plans/closure/public-deployment/030-status.md` | None. Corrective over M029, which is closed; ADR-0028 stands unamended. Implemented and closed at baseline `0bd84932`; the closure is `closed` after the cross-highlight rule set was extended to the derived bucket bound, the aligned table's caption stated the series' model coverage, and an eight-bucket week was captured live with the newest column's hover measured against a neighbouring row. |
| 31 | closed | `plans/implementation/public-deployment/031-per-model-figures-a-leaderboard-and-a-methodology.md` | `plans/closure/public-deployment/031-status.md` | None. Hard dependencies M015, M017, M022, and M028 are closed, and ADR-0029 is accepted. Implemented and closed at baseline `545de6c1`; the closure is `closed` after each model's own token, cache and latency figures, the ranked leaderboard, and the methodology block landed, with the served markup captured live. |
| 32 | closed | `plans/implementation/public-deployment/032-a-fixed-preceding-period-and-the-change-against-it.md` | `plans/closure/public-deployment/032-status.md` | None. Hard dependency M031 is closed, and ADR-0029 is accepted. Implemented and closed at baseline `545de6c1`; the closure is `closed` after the fixed preceding period and the change against it landed, with the served markup captured live against a model that has a change and a model that has none. |
| 33 | closed | `plans/implementation/public-deployment/033-the-trailing-thirty-day-window.md` | `plans/closure/public-deployment/033-status.md` | None. Hard dependencies M031 and M032 are closed, and ADR-0030 is accepted. Implemented and closed at baseline `6dcbbb86`; the closure is `closed` after the third fixed window, the window control, and the cross-highlight's derived bucket bound landed, with the served markup captured live. |
| 34 | closed | `plans/implementation/public-deployment/034-the-methodology-in-one-sentence-each.md` | `plans/closure/public-deployment/034-status.md` | None. Hard dependencies M031 and M033 are closed, and ADR-0029 decision 4 is the contract the copy keeps. Implemented and closed at baseline `4399fcd3`; the closure is `closed` after every methodology definition became one sentence at most and a tooling guard pinned the rule, with the served markup captured live. |
| 35 | closed | `plans/implementation/public-deployment/035-a-caller-chosen-statistics-window.md` | `plans/closure/public-deployment/035-status.md` | None. ADR-0031 is accepted and decides the period a visitor may name, its bounds, its validation, its cache key, and its read cost. Implemented and closed at baseline `585a089f`; the closure is `closed` after the caller-chosen period, its closed vocabulary, validation, cache key, and native period control on the public statistics page landed. |
| 36 | closed | `plans/implementation/public-deployment/036-unique-users-and-weekly-retention.md` | `plans/closure/public-deployment/036-status.md` | None. ADR-0032 is accepted and decides whether a member-derived count may be published, the minimum denominator, the cohort, and the member-keyed aggregate. Implemented and closed at baseline `585a089f`; the closure is `closed` after the distinct-member count with its five-member minimum and the weekly-retention figure with its withheld cohort landed. |
| 37 | closed | `plans/implementation/public-deployment/037-market-share-by-provider.md` | `plans/closure/public-deployment/037-status.md` | None. ADR-0032 is accepted and decides whether a provider may be named, which provider dimension is published, and the disclosure rule. ADR-0035 qualifies that decision's window list as the aggregate-backed periods of ADR-0031's vocabulary, so a request-backed period publishes no provider share. Implemented and closed at baseline `585a089f`; the closure is `closed` after the provider share, its one-percent rule, and the *Other providers* row landed. |
| 38 | closed | `plans/implementation/public-deployment/038-market-share-by-model-author.md` | `plans/closure/public-deployment/038-status.md` | None. ADR-0032 is accepted and decides where the model-to-author mapping comes from, who owns it, and whether an author may be named. Implemented and closed at baseline `585a089f`; the closure is `closed` after the operator-configured model-to-author map, the *Unmapped models* row, and the page's statement that the mapping is operator-set landed. |
| 39 | closed | `plans/implementation/public-deployment/039-cost-per-session.md` | `plans/closure/public-deployment/039-status.md` | None. ADR-0032 is accepted and refuses the figure, so no cost, session boundary, currency, unit, or rounding rule is decided. Implemented and closed at baseline `585a089f`; the closure is `closed` after the cost-per-session figure was refused without publishing a cost panel. |
| 40 | closed | `plans/implementation/public-deployment/040-a-geographic-breakdown.md` | `plans/closure/public-deployment/040-status.md` | None. ADR-0032 is accepted and decides whether geography may be published, at what granularity, from what source, and under what ingress trust rule. Implemented and closed at baseline `585a089f`; the closure is `closed` after the country-granularity breakdown, bundled address-to-country asset, and five-request minimum landed. |
| 41 | closed | `plans/implementation/public-deployment/041-benchmark-scores.md` | `plans/closure/public-deployment/041-status.md` | None. ADR-0032 is accepted and decides whether a third party's score may be published, which source may be credited, and the attribution and freshness rules. Implemented and closed at baseline `585a089f`; the closure is `closed` after the third-party benchmark panel, its attribution, and its per-model hide flag landed. |
| 42 | closed | `plans/implementation/public-deployment/042-per-model-and-comparison-pages.md` | `plans/closure/public-deployment/042-status.md` | None. ADR-0033 is accepted and decides the route family and its bound, the comparison's form, the sitemap's rule, and the canonical. Implemented and closed at baseline `585a089f`; the closure is `closed` after the bounded per-model and comparison route family and the declared-origin canonical landed. |
| 43 | closed | `plans/implementation/public-deployment/043-a-percentile-over-the-thirty-day-window.md` | `plans/closure/public-deployment/043-status.md` | None. ADR-0034 is accepted and decides the measure, the quantiles, the distribution the aggregate store must carry, and the resolution the published figure claims. ADR-0035 qualifies its decision 4: a quantile read from the histogram's open-ended band is published as a lower bound marked as one. Implemented and closed at baseline `585a089f`; the closure is `closed` after the thirty-day time-to-first-token percentile was read from the fixed aggregate histogram. |
| 44 | closed | `plans/implementation/public-deployment/044-the-statistics-documentation-the-caller-chosen-period-left-stale.md` | `plans/closure/public-deployment/044-status.md` | None. Corrective over M035, which is closed; ADR-0031, ADR-0032, and ADR-0035 stand unamended. Implemented and closed at baseline `274193fd`; the closure is `closed` after the deployment guide and the agent instruction file described the shipped page and a tooling guard kept both from drifting back. |
| 45 | closed | `plans/implementation/public-deployment/045-the-nine-closure-records-and-their-evidence.md` | `plans/closure/public-deployment/045-status.md` | None. Corrective over M035 through M043, which are closed; no decision record is needed. Implemented and closed at baseline `274193fd`; the closure is `closed` after the nine records' citations, paths, execution accounts, and vocabulary were corrected and a tooling guard checked every record's evidence. |
| 46 | closed | `plans/implementation/public-deployment/046-the-author-map-and-the-period-cache-identity.md` | `plans/closure/public-deployment/046-status.md` | None. Corrective over M038, which is closed; the reload classification stays `Live`, and ADR-0031 and ADR-0032 stand unamended, because the cache keeps its key and the mapping's identity rides inside the entry. Implemented and closed at baseline `274193fd`; the closure is `closed` after the operator's model-to-author mapping became part of the period projection's identity. |
| 47 | closed | `plans/implementation/public-deployment/047-the-declared-public-model-offering.md` | `plans/closure/public-deployment/047-status.md` | None. ADR-0036 is accepted; one additive migration; a console editor with a bootstrap action and a read-only CLI; publication only, so admission, routing, discovery, and `/v1/models` are unchanged. Implemented and closed at baseline `526bc67d`: the stored declaration, the routing owner's servable accessor, the console editor, and the read-only CLI landed. |
| 48 | closed | `plans/implementation/public-deployment/048-the-model-fact-sheet-and-its-provenance.md` | `plans/closure/public-deployment/048-status.md` | None. Hard dependency M047 is closed and ADR-0036 is accepted; ADR-0032 decisions 3-5 supply the author, attribution, and freshness rules; no new store and no new cache. Implemented and closed at baseline `526bc67d`: the pure fact module, its five classes, the limits precedence, the price join, and the benchmark join landed. |
| 49 | closed | `plans/implementation/public-deployment/049-the-model-directory-and-its-pages.md` | `plans/closure/public-deployment/049-status.md` | None. Hard dependencies M047 and M048 are closed; ADR-0036 qualifies ADR-0033 decision 1 and the leaderboard bound of decision 4; the route family and its bounded segment rule stay. Implemented and closed at baseline `526bc67d`: the directory, a page for every published model, the navigation entry, and the sitemap bounded by the offering landed. |
| 50 | closed | `plans/implementation/public-deployment/050-a-comparison-the-visitor-may-choose.md` | `plans/closure/public-deployment/050-status.md` | None. Hard dependency M049 is closed; ADR-0036 qualifies ADR-0033 decision 3 and ADR-0024 decision 8 for the pair, in the shape ADR-0031 established for the period. Implemented and closed at baseline `526bc67d`: two bounded selects over the published vocabulary, the server-selected default pair, and the unfiltered canonical landed. |
| 51 | closed | `plans/implementation/public-deployment/051-the-model-facts-the-instance-supplies.md` | `plans/closure/public-deployment/051-status.md` | None. No hard dependency; ADR-0032 and ADR-0036 are accepted and M041 is closed. The external enrichment engine stays deferred, and the legacy flat plan 161's premise is superseded. Implemented and closed at baseline `526bc67d`: the audited fact-supply service, the merge-preserving refresh, the command-line surface, and the truthful configuration notice landed. |
| 52 | closed | `plans/implementation/public-deployment/052-the-reference-aligned-public-surface.md` | `plans/closure/public-deployment/052-status.md` | None. No hard dependency; ADR-0022, ADR-0026, and ADR-0036 are accepted and M047 to M051 are closed. A polish pass over closed scope: no figure, window, section, route, query, palette role, or program changed. Implemented and closed at baseline `526bc67d`: the page head, the fact tables' roles, the connected metric strip, the unknown value, the freshness stamp, the phone-width floors, the reading measure, and the whole column label landed. |
| 53 | closed | `plans/implementation/public-deployment/053-the-reference-aligned-charts-and-sections.md` | `plans/closure/public-deployment/053-status.md` | None. No hard dependency; ADR-0022, ADR-0026, ADR-0028, ADR-0029, and ADR-0036 are accepted and M047 to M052 are closed. A polish pass over closed scope: no published figure, window, section, route, query, palette role, font, or program changed. Implemented and closed at baseline `526bc67d`: the dense traffic columns with their labels across the top, the chip legend, the model page's own daily area chart over its raw strip, the aligned table of the same figures, and the flat sections with their section heads landed. |
| 54 | closed | `plans/implementation/public-deployment/054-the-member-surface-is-the-public-product.md` | `plans/closure/public-deployment/054-status.md` | None. No hard dependency; ADR-0019, ADR-0022, ADR-0026, and ADR-0028 are accepted and M017 and the on-prem member access line are closed. A polish pass over closed scope: no route, query, figure, stored value, migration, or configuration leaf changed. Implemented and closed at baseline `526bc67d`: the member surface's own module, the public sign-in page, the member's own overview, the unified profile-and-role gate, and the console's default anchor rule landed. |
| 55 | closed | `plans/implementation/public-deployment/055-the-members-own-client-configuration.md` | `plans/closure/public-deployment/055-status.md` | None. No hard dependency; ADR-0019, ADR-0026, and ADR-0028 are accepted and M005, M015, M017, and M054 are closed. A capability milestone: it renders the eleven client targets that already exist for the member's own models and the origin this instance declares for its public surface, adds one member route, and adds no public route, published figure, stored value, migration, or configuration leaf. Implemented and closed at baseline `2e9a1a6f`: the narrow client-snippet context, the member's own model projection, the two member routes, the corrected client-setup documentation topic, and the guards that keep a member-facing configuration free of a resolved secret and of a LAN-derived base URL landed. |
| 56 | closed | `plans/implementation/public-deployment/056-the-members-support-and-service-state-surfaces.md` | `plans/closure/public-deployment/056-status.md` | None. No hard dependency; ADR-0019, ADR-0026, and ADR-0027 are accepted and M005, M015, M017, and M054 are closed. A capability milestone: one operator-stored contact destination, one member route carrying the contact and an allowlisted projection of the instance's own service state, one migration, and no public route, published figure, incident store, or outbound probe. Implemented and closed at baseline `2e9a1a6f`: the additive migration that gives the site-content singleton its contact column, the console editor field, the member route carrying the contact, the intake paths, and the allowlisted service-state projection, and the guard that keeps the page free of a provider, an account, and a count, landed. |
| 57 | closed | `plans/implementation/public-deployment/057-the-members-own-request-log.md` | `plans/closure/public-deployment/057-status.md` | None. No hard dependency; ADR-0019, ADR-0026, and ADR-0032 are accepted and M005, M015, M017, and M054 are closed. A capability milestone: a request identifier on the response the endpoint produces, a bounded read of the member's own logical requests over the index that already exists, one member route, and no migration, stored value, public route, or published figure. Implemented and closed at baseline `2e9a1a6f`: the request identifier on every post-admission inference response, the extended member-scoped read of the member's own logical requests, the member route with the credential label joined, and the guard that keeps the forbidden columns out, landed. |
| 58 | closed | `plans/implementation/public-deployment/058-the-member-client-configuration-corrective.md` | `plans/closure/public-deployment/058-status.md` | None. Corrective over M055, which is closed; ADR-0019 and ADR-0028 are accepted and no hard dependency is open. A polish milestone: one shared derivation of the base-URL root, a member context that derives its root from its own normalised base URL, and a percent-encoded model chooser query value. No route, published figure, stored value, migration, or configuration leaf, and the operator's command-line output is unchanged apart from the `opencode` renderer's own wall-clock warning timestamp. Implemented and closed at baseline `6a4c49e1`: the shared derivation, the five production sites that route through it, the encoded chooser, the escaped-once model note, and the guard that keeps the member path from growing a second derivation landed. |
| 59 | closed | `plans/implementation/public-deployment/059-the-response-request-identifier-corrective.md` | `plans/closure/public-deployment/059-status.md` | None. Corrective over M057, which is closed; ADR-0019 and ADR-0032 are accepted and no hard dependency is open. An invariant milestone: one owner writes the member-facing `x-eggpool-request-id` and the pre-existing `x-proxy-request-id` from one bounded value on every post-admission response, the published documentation states the relationship, and the M057 plan's false sentences are corrected. No header is withdrawn, and the request path's writes are unchanged. Implemented and closed at baseline `6a4c49e1`: the one owner that writes both names, the ingress block for the alias, the published documentation's statement of the relationship, and the three corrected sentences of the M057 plan landed. |
| 60 | closed | `plans/implementation/public-deployment/060-public-page-read-consolidation-and-validators.md` | `plans/closure/public-deployment/060-status.md` | None. No hard dependency; ADR-0017, ADR-0019, ADR-0024, ADR-0028, and ADR-0032 are accepted and the pricing projections are not cached. A polish milestone: consolidated site-content and published-model reads, on-demand catalog parsing, and fresh ETag/304 support for visitor-independent public HTML; no script, route, stored value, migration, or configuration leaf changes. Implemented and closed at baseline `595db2e4`: `site_content` and `published_models` take one acquisition each, directory/model/comparison pages two, catalog JSON is parsed only for page-bounded rows, eligible public HTML carries fresh ETag/304 and `Cache-Control: no-cache` with session-bearing responses excluded, and both pricing projections are read fresh on every request. |
| 61 | closed | `plans/implementation/public-deployment/061-public-surface-presentation-corrective.md` | `plans/closure/public-deployment/061-status.md` | — |
| 62 | closed | `plans/implementation/public-deployment/062-member-surface-presentation-corrective.md` | `plans/closure/public-deployment/062-status.md` | — |
| 63 | closed | `plans/implementation/public-deployment/063-security-event-payment-codes-schema-corrective.md` | `plans/closure/public-deployment/063-status.md` | — |
| 64 | closed | `plans/implementation/public-deployment/064-public-statistics-model-label-corrective.md` | `plans/closure/public-deployment/064-status.md` | — |
| 65 | closed | `plans/implementation/public-deployment/065-member-shell-scroll-gutter-corrective.md` | `plans/closure/public-deployment/065-status.md` | — |
| 66 | closed | `plans/implementation/public-deployment/066-model-info-refresh-lifecycle-and-console-truthfulness-corrective.md` | `plans/closure/public-deployment/066-status.md` | — |
| 67 | closed | `plans/implementation/public-deployment/067-operator-model-fact-publication-and-provenance-corrective.md` | `plans/closure/public-deployment/067-status.md` | — |
| 68 | closed | `plans/implementation/public-deployment/068-model-discovery-and-member-metadata-truthfulness-corrective.md` | `plans/closure/public-deployment/068-status.md` | — |
| 69 | closed | `plans/implementation/public-deployment/069-model-info-cli-and-operator-documentation-truthfulness-corrective.md` | `plans/closure/public-deployment/069-status.md` | — |
