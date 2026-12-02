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
  (see M006).
- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md`
  (prepaid balance, plan allowance, and the operator payment boundary).

## 1. Purpose and ownership boundary

This subsystem owns the operator-visible path from a `local`-profile
installation to an opt-in public deployment: the profile selector and its
fail-closed prerequisites, downstream limit windows that can express
subscription-style periods, plans as durable commercial policy bundles,
per-account redistribution attestation, a public site surface with operator
customization, self-service registration, and the metering/settlement boundary
that a paid profile charges from.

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
  it.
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
  surface.

## 4. Current state

Baseline: branch `feat/routing-exposure-provider-family-correction` at
`3ac4f8b8` plus an uncommitted change set (M005/M010) and the ADR-0013
amendment.

**Identity and access.** Creation is operator-only: `create_member*` and the
fenced variants in `rust/src/identity.rs`, surfaced as `POST /admin/users/create`
and `eggpool users add`. There is no registration route, no email delivery of
any kind, and no CAPTCHA or proof-of-work. `rust/src/web_session.rs` throttles
`/login` per username and per IP over a 15-minute window; nothing throttles an
unauthenticated signup. Admin mutations carry a session fence and write admin
audit rows; a public path has no actor to fence on and needs its own authority
statement.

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

## 8. Cross-cutting requirements

**Storage and migration.** Append-only migrations only; `0059`/`0062` CHECK
vocabularies change by table rebuild following `0068`. Every new migration
needs its checksums entry. No edit to v1–v69.

**Protocol and compatibility.** Public `FiniteRequest`/`CompactAdmittedRequest`
shapes and the `/v1/models` response are unchanged. Inference surfaces stay as
they are; a public profile changes who may call them, not what they are.

**Security and auth.** Unauthenticated surfaces arrive with per-IP budgets,
bounded state, and no credential in diagnostics. Admin authority is unchanged.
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
  dropping the account.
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
| 8 | blocked | `plans/implementation/public-deployment/008-public-profile-scale-qualification.md` | — | Operational: representative hardware. The measured envelope covers at most 16 concurrent streams. |
| 9 | closed | `plans/implementation/public-deployment/009-prepaid-allowance-ledger-and-admission-debit.md` | `plans/closure/public-deployment/009-status.md` | — |
| 10 | blocked | `plans/implementation/public-deployment/010-operator-payment-boundary-and-auto-top-up.md` | — | Interface: the operator's billing service. M009 is closed; the implementation is in place and no closure can be claimed until a real operator-side run verifies checkout, the credit confirmation, and a top-up delivery. |
