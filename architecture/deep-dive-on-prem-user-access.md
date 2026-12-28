# Deep Dive: On-Prem User Access

Back to [Architecture](README.md). See also the review index in
[overview.md](overview.md), [Database](deep-dive-database.md),
[Security](deep-dive-security.md), [Dashboard](deep-dive-dashboard.md), and
[Request lifecycle](deep-dive-request-lifecycle.md).

This deep dive covers the shipped on-prem user-access stack: local downstream
identities, their credentials, the browser session boundary, the per-user and
instance-global budget intersection, and the versioned model policy. It
describes what the shipped runtime does; it does not restate plan or closure
history.

## Ownership boundary

The subsystem is five flat runtime modules plus two HTTP adapter surfaces.
EggPool does not execute tools. Client-executed tool calls stay in the
wire codecs, and the content-free gateway audit export is a read of the
existing administration and request tables.

| Path | Owns |
|---|---|
| `rust/src/identity.rs` | Local user records, password hashes, personal API credentials, the administrative audit trail, request attribution, and the content-free gateway audit export |
| `rust/src/web_session.rs` | Opaque browser sessions, the CSRF digest, and bounded local login throttling |
| `rust/src/security_events.rs` | Closed-vocabulary authentication/authorization events, bounded aggregation, retention, and the non-blocking sink |
| `rust/src/runtime_lifecycle/process.rs` + `rust/src/task_supervisor.rs` | Process-owned event sink/writer wiring, supervised draining, and bounded shutdown flush |
| `rust/src/model_policy.rs` | Versioned, user-specific model authorization (profiles, exact rules, per-user overrides, instance denials) |
| `rust/src/user_budget.rs` | Durable per-user budget rules, admission holds, attempt usage, and settled usage windows |
| `rust/src/instance_budget.rs` | The instance-global budget scope intersected with the per-user rules |
| `rust/src/server/auth.rs` | Browser login, session cookies, CSRF forms, and forwarded-HTTPS validation |
| `rust/src/server/dashboard/admin.rs` | The admin and member HTML surfaces and their form handlers |

The boundary is deliberately narrow:

- `rust/src/db/` owns the SQLite connection, the gate, the transactions, and
  the embedded migration chain. Identity and security-event tables are additive
  migration artifacts; every read and write goes through the same `Database`
  handle, and the subsystem opens no second writer.
- `rust/src/coordinator/` owns request admission, durable publication, and
  terminal settlement. Hosted model turns enter through its ordinary
  attributed endpoint. The hosted controller does not add retry, provider
  selection, or finalization ownership.
- `rust/src/routing/`, `rust/src/quota/`, and `rust/src/health/` keep owning
  upstream provider accounts, provider quota, and provider health. Downstream
  user budgets are independent of provider quota and never share a counter.
- `rust/src/server/` owns HTTP credential extraction, the browser session and
  CSRF boundary, and the route-role gates. The subsystem owns no router.
- `rust/src/operations/` and `rust/src/runtime.rs` own the local CLI surface
  (`eggpool users …`), which renders and dispatches only.

There is no provider-secret web editor, no public signup, no organization or
tenant identifier, and no external IAM. The upstream provider accounts in
`accounts/` remain operator-owned and are never exposed to a downstream user.

## Identity and credential model

`identity.rs` owns the local downstream identity. Usernames are 1–64 ASCII
letters, digits, dots, underscores, or hyphens, stored both as entered and
as a lowercase `normalized_username` with a unique index. Passwords are 12–1024
bytes.

Password hashing is Argon2id with fixed parameters (`m = 19456`, `t = 2`,
`p = 1`) and a per-password salt. `verify_password` rejects any stored hash
whose algorithm, version, or parameters differ from the pinned values, so a
weakened or foreign hash cannot be accepted. One process-wide semaphore sizes
both hashing and verification from a code-owned CPU-derived budget
(`hash_worker_budget`): available parallelism clamped to a floor of two and a
ceiling of eight workers, with roughly 19 MiB of Argon2 working memory per
active worker (at most about 152 MiB at the ceiling). The budget is computed
once from `std::thread::available_parallelism` and has no configuration leaf
or environment override. A permit waits at most the existing five seconds and
returns the existing `HashWorker` refusal when the budget is saturated instead
of queueing unbounded blocking work; the permit is owned by the blocking
closure until the Argon2 work exits, even if the async caller is cancelled.
Hashing runs in `spawn_blocking` *before* the SQLite gate is acquired, so the
current-thread runtime stays responsive and a slow hash never holds the single
database gate. An unknown username is verified against a lazily initialized
dummy hash, so a missing user and a wrong password take the same work.

Personal API credentials are high-entropy `epk1_<selector>_<secret>` tokens.
Only the SHA-256 digest is stored; the row is found by the non-secret
selector and the final digest comparison is constant-time. Credential labels
are 1–80 bytes, and the default scope set is
`inference,discovery,integrations`. The plaintext token is shown exactly
once at issue time and is never recoverable afterwards.

The access-state singleton in `user_access_state` has exactly four states:

- `legacy_unmigrated` — an existing deployment that still authenticates with
  the configured shared server key;
- `fresh_uninitialized` — a brand-new schema with no administrator yet;
- `admin_initialized` — the first administrator exists but the shared-key
  path has not been retired;
- `managed` — managed access is in force.

`enable_managed` moves the singleton to `managed` and is the explicit,
audited step that retires legacy access. `bootstrap_admin` creates the sole
initial administrator and its first inference-only personal credential in one
transaction. A partial unique index (`users_one_active_admin`) makes a second
active administrator impossible at the schema level, and `LastAdminProtected`
refuses to disable the last active administrator.

Every authenticated request carries an `AuthenticatedPrincipal`
(`user_id`, `credential_id`, `role`, `scopes`, `auth_epoch`, and a
`PrincipalKind` of `agent_token`, `browser_session`, or `legacy_shared_key`).
The same principal produces a `RequestAttribution`, which is snapshotted into
the request row at publication time. `auth_epoch` is bumped on credential
revocation and password reset, so a snapshot taken before the change can no
longer be presented as current.

### Agent-token scope boundary

`identity::required_agent_scope` maps only these known agent surfaces, and
`server/middleware.rs` checks the mapped scope after verifying an agent token
and before the route handler:

| Scope | Paths |
|---|---|
| `inference` | `/v1/chat/completions`, `/v1/messages`, `/v1/responses`, `/v1/responses/compact`, `/v1/embeddings`, `/api/user-budget` |
| `discovery` | `/v1/models` |
| `integrations` | `/api/integrations/v1/profile` |

Current token issuance grants all three scopes. Missing scope returns HTTP 403
with `detail.code = "required_scope_missing"` without echoing scope values.
The check applies only to `PrincipalKind::AgentToken`; browser sessions and
legacy shared keys retain their existing behavior. Unknown `/v1/*` paths have
no mapping and continue to the ordinary route-level 404.

## Browser session and CSRF boundary

`web_session.rs` owns browser sessions. A session token is
`eps1_<selector>_<secret>`; only its SHA-256 digest and the CSRF digest are
persisted. Session lookup is by selector followed by a constant-time digest
comparison, so a stolen selector alone is not a session.

Session rows carry a 7-day expiry, a 12-hour idle-use window, and an explicit
revocation timestamp. A session check is one read-only `ReadKind::Session`
acquisition (`web_session::authenticate`); the `last_used_at` refresh runs as
a separate acquisition only when it is due, at most once every 15 minutes,
and a refresh write failure still fails authentication closed. The idle
window is one shared constant (`SESSION_IDLE_WINDOW`) for authentication, the
session fence, and retention disposition. Both cookies are `HttpOnly; SameSite=Lax`, and both gain `Secure`
when the request is determined to be secure. The CSRF cookie is deliberately
not `Strict`: a `Strict` cookie is withheld on a cross-site top-level
navigation, so a deep-linked operator's page would arrive without it, and the
account page derives its hidden CSRF field from the cookie alone. `Lax` still
withholds the cookie on a cross-site unsafe request, so the server-side
same-origin check stays the authoritative defense and the double-submit token
stays defense in depth.

`server/auth.rs` owns the transport side of the boundary. A login form is
refused unless the connection is local or is fronted by a trusted HTTPS proxy;
the refusal page names the SSH-port-forward and reverse-proxy paths instead
of asking for a password over an unsafe transport. Unsafe methods require
same-origin, and every browser-originated mutation additionally carries a CSRF
form field verified against the session's CSRF digest.

The sign-in page, the account page, the account-error page, the transport
refusal, the member landing page, and the member refusal all render through one
document builder, so a browser never meets an unstyled fragment. Every sign-in
failure — transport, origin, throttle, and unavailable service alike — renders
that document with a `role="alert"` message. Every sign-in response carries
`Cache-Control: no-store`, because `/login` is an unconditionally public path
that the middleware returns from before it applies that header.

Login throttling is local, bounded, and unpersisted: a 15-minute window with 10
failures per account, 30 per peer IP, 30 personal-token attempts per peer IP,
and a 2048-bucket capacity. The account bucket is keyed on the normalized
username alone, so the ten-failure budget belongs to the account rather than to
an (account, source address) pair: an attempt from a new address does not reset
it. The account check is a hard refusal consulted before the credential check,
so an exhausted account budget is not broken by a correct password. A
successful sign-in clears the account bucket only; the per-peer bucket
deliberately survives, because clearing it would let any valid account reset an
address's cross-account failure budget and multiply that address's brute-force
throughput without bound. Failed token digests are remembered for one second so
a repeated wrong token is rejected before it reaches SQLite.

In multi mode the same login limits, window, bucket capacity, and eviction
order are stored in `coordination_throttles` and shared across nodes. Each
operation locks only its hashed namespace keys — account and IP together in
sorted/deduplicated order for `login_allowed` and failure recording, account
for `clear_login_failures`, and registration/personal-token keys for their
operations — plus the shared node-lease key; lock names never expose raw
usernames, IP addresses, or tokens. Where a missing or expired key needs the
exact live bucket count or oldest-row eviction, a two-pass outer retry
pre-locks only the narrow login-bucket or registration-bucket namespace gate
before `BEGIN`; existing active keys never take that gate and update under
their subject key alone. Registration keeps its typed
`Admitted`/`Exceeded`/`AtCapacity` verdicts, login and token buckets keep
exact eviction order, and clearing removes only the matching login-account
row. Every shared operation verifies the live node lease read-only, uses
database time, and fails closed on lease, database, or cancellation failure;
session, CSRF, cookie, status/`Retry-After`, and account-enumeration responses
are unchanged, and no auth outcome is lease-cached.

`web_session::SessionFence` is the transaction-time fence for browser-originated
mutations. It binds a mutation to the exact session and privilege snapshot
that middleware admitted, so a revocation, password reset, role change, or
disablement that lands before the commit makes the write fail closed instead
of racing through.

## Security-event audit

`security_events.rs` records a closed vocabulary of authentication and
authorization outcomes through a bounded non-blocking channel. The process-owned
writer batches events into minute aggregates through the existing SQLite
handle; a full queue increments a drop counter and never delays an auth
response. Rows contain only an event code, outcome, principal kind, count,
window, and an optional internal user id—never a username, credential, token,
raw IP, path, prompt, header, or body. Rows are retained for 30 days or at most
10,000 entries, whichever limit binds first. The administrator-only audit page
resolves a username for display and shows `-` if the user no longer exists;
the gateway audit export remains unchanged.

## Model policy

`model_policy.rs` owns versioned, user-specific model authorization. The
durable state is a singleton `policy_state` row carrying a monotonic
`revision`, plus `policy_profiles`, `profile_model_rules`,
`user_profile_assignments`, `user_policy_overrides`, and
`instance_model_denials`.

Policy mutations advance the revision in the same SQLite transaction as the
mutation, and SQLite triggers advance it when user state, role, or auth epoch
changes. The bounded process cache (256 users) is checked against the revision
before a new request is served, and the request then holds an immutable
`ModelPolicySnapshot` for its whole lifetime — a mid-request policy change
cannot alter an already-admitted decision.

The effective decision is ordered: an exact instance denial wins, then an
exact per-user override, then the assigned profile's exact rule, and finally
the profile's default effect. With no profile, the role-safe default applies:
an administrator is allowed and a member is denied. Catalog and integration
identifiers carry the provider as a suffix, so a rule may match the exact
`provider/model` pair or the bare model. A profile may also name a single
permitted client recommendation; a preferred model that the profile does not
allow is rejected rather than silently widened.

Denial precedes upstream dispatch. The policy also filters the model catalog
and the authorized virtual-model ids a member can see, so a denied model is
not discoverable either.

### Funding-source rate ceilings

`model_policy.rs` owns the plan and prepaid rate-tier candidates and the
`resolve_rate_tier` boundary. For allowance-accounted admission, publication
chooses the actual funding source from the split and resolves the corresponding
ceiling set: plan-funded requests use the plan tier, while prepaid-funded and
zero-hold/free requests use the prepaid tier. With accounting disabled there is
no funding-source split or prediction, so the existing assignment-based tier
continues to apply.

Rate-tier selection changes ceilings, not the authorization decision above.
The resulting limits remain additional to per-member rules and instance
ceilings; they cannot widen either, and the shared concurrency pool remains per
member rather than per funding source.

On an operator-public profile, each source-specific tier is resolved for a
non-administrator before request-body reading. If the selected plan or prepaid
tier is wholly empty, the effective tier is the code-owned default: 2 concurrent
requests, 30 requests per minute, and 20,000 tokens per second. A partial tier
is used exactly as stored; unset dimensions do not inherit the default.
Administrators and `local` instances are unchanged. The request-rate check and
the token/concurrency consumers share the same admission snapshot, while
ADR-0016 still selects the funding source. This default is not a spend cap and
does not create profile or budget state.

## Budget intersection

`user_budget.rs` and `instance_budget.rs` share one contract. A rule names a
window (`day` or `month`, on UTC calendar boundaries), an optional
`model_id`, and up to four ceilings (`max_requests`, `max_tokens`,
`max_microdollars`, `max_concurrent`). `model_id = NULL` means every model;
a rule with a `model_id` matches that exact model.

Each rule carries an explicit enforcement mode:

- `estimated` (the default) holds the request-size token projection and the
  fallback microdollar estimate;
- `hard` reserves the admission worst case — the input bound plus the
  caller's output cap, converted at the operator-configured
  `[providers.<id>.budget]` tariff — and records the bound and the price
  provenance on the reservation row.

`hard` enforcement fails closed. An unbounded output, an unknown tariff, or an
arithmetic overflow denies with `BudgetNotEnforceable` before any upstream
submission. Pre-existing rules stay `estimated` until an administrator
explicitly promotes them.

The per-user scope and the instance-global scope are intersected, not
composed additively: a request must satisfy both. Checks and holds run in the
same publication SQLite transaction as the request/attempt/provider
reservation, so a concurrent request for the last remaining slot cannot pass
on a stale preflight. A retry extends the existing logical hold without
incrementing the request count. Attempt facts are retained idempotently, and
terminal finalization settles exactly one daily and one monthly usage bucket
in the transaction that terminalizes the request. Unknown usage consumes the
remaining estimate and increments explicit unknown counters rather than
being reported as zero.

There is exactly one instance-wide scope and no second database writer.
Instance tables carry no user reference, so the global counters survive a user
being disabled or removed and also cover unattributed (legacy shared-key)
requests. When no instance rule exists, publication takes no instance hold and
writes no instance rows, so a single-administrator workload is unchanged apart
from the measured lookup overhead.

## Commercial plans

A commercial plan is a named bundle of model authorization and per-window
limits. It is not a second evaluator: `rust/src/commercial_plan.rs` is the
only writer of plan-sourced budget rules, and it materializes them into the
ordinary `user_budget_rules` table, which the existing evaluator already
reads.

`user_budget_rules` gained a `source` column (`adhoc` or `plan`) and a
`plan_id`, and the unique scope index widened to
`(user_id, ifnull(model_id, ''), window, source)` so one ad-hoc and one
plan rule may coexist for the same model and window. Both rows are evaluated,
so a plan can only tighten: the tighter cap decides, exactly as an
instance-global ceiling intersects a user rule. The ad-hoc mutations are
scoped to `source = 'adhoc'`, so an operator's own rule is never destroyed
by a plan operation and a plan operation never touches one.

The durable tables are `commercial_plans`, `commercial_plan_limits`, and
`user_plan_assignments`. Assignment is one transaction: it validates the
actor and the user, bumps the assignment version by compare-and-swap, removes
the rows the previous plan created, inserts the new plan's rows, upserts the
policy-profile assignment, and appends the audit row. A failure at any step
rolls back all of them together. A plan that references a policy profile
records the displaced profile so clearing the plan restores the operator's own
assignment. Deleting a plan that is still assigned is refused, not cascaded.

The plan's price and interval are display metadata. Nothing in admission,
settlement, or diagnostics treats them as money owed.

## Admin and member surfaces

`server/dashboard/admin.rs` owns the HTML surfaces and their form handlers.
Every handler is a thin adapter: it validates the CSRF form field, resolves
the actor, and delegates to `identity.rs`, `model_policy.rs`, or
`personal_upstream.rs`.

Admin surfaces: `/users`, `/profiles`, `/usage`, `/admin/audit`, and the
`/admin/users/*` action family (create, state, password, token, revoke
tokens, profile assignment, override add/remove, budget, personal-upstream
grant and remove), the
`/admin/budget/instance*` family, and the `/admin/profiles/*` family (create,
default, update, delete, rule add/remove, preference).

Member surfaces: `/login`, `/logout`, `/account`, `/account/landing`,
`/account/password`, `/my-account`, `/my-account/models`, `/my-account/upstreams`,
`/my-account/upstreams/remove`, `/account/tokens`,
`/account/tokens/revoke`, `/usage`, and `/api/user-budget`. The personal
upstream form lives on My account. It is not a navigation item. The key field
is rendered only when that member's effective grant is allow, and a personal
API token cannot post it.

A member who signs in lands on `/account/landing`, which links the member
destinations (`/my-account`, `/my-account/models`, `/usage`) and exposes no
administrative route and no administrative datum, so the member surface is
reachable without knowing a URL. The same member destinations are the only
links in the navigation of `/my-account`, `/my-account/models`, and `/usage`.
An administrator keeps the operator navigation on those pages. An administrator who signs in lands on
`/account`, which links back to the dashboard overview.

The administrator's `/account` page renders inside the console shell
(`dashboard_standalone_page`) with the configured theme, topbar, navigation,
`dashboard.css`, and `theme.css`; the overview link and the password and logout
forms remain. Its password form uses the shared `.form-stack` and `.form-field`
layout with the label above the control and help below it, states `Use at least
12 characters.` in a `.field-help` line tied to `new_password` by
`aria-describedby`, and has no confirmation field; field names, action, CSRF,
autocomplete, `minlength`, `maxlength`, `required`, statuses, redirects, and the
12-character validation are unchanged. A public-member branch still returns
`member_surface::member_document`, and the non-admin closed-instance branch
keeps its current document.

Usage projections stay inside one window kind. The administrator usage page
shows the current UTC day and the current UTC month as separate tables.
A member sees their own rows labeled day or month, the remaining allowance
on their own current windows, and the configured instance ceilings. Instance
usage totals stay on the administrator `/api/user-budget` response.

The route-role gate lives in `server/middleware.rs`, not here. A non-administrator
browser principal is confined to the member surfaces; an administrator-only
path answers `403` with a page that names the refusal and points at the member
surface instead of leaking its existence. A principal that must change its
password is redirected to the account surface rather than to the surface it
asked for. The administrative audit trail (`user_admin_audit`)
records the actor, the action, the target kind, and the target id only —
never a password, a token, or any other secret.

The local CLI surface is `eggpool users`, whose subcommands are `bootstrap`,
`add`, `disable`, `enable`, `show`, `list`, `reset-password`, `token`,
`revoke`, `enable-managed`, `policy`, `budget`, `global-budget`,
`defaults`, and `upstream`. `upstream add` reads the key from a TTY or
`--secret-stdin` and writes it only to the config-adjacent `.env`.

## Public site content and stats

The console-owned public site store lives in `rust/src/public_site_content.rs` and migration
v79. `public_site_state` is the instance singleton for the stats switch, currency label, and
nullable branding overrides; `public_site_pages` holds the fixed page slugs and their bounded
plain-text fields. A stored value wins over its configured `[public_site]` leaf. If there is no
stored override, the configured baseline is used, then the embedded default.

The editor is `/admin/site`. `write_state`, `write_page`, and `set_plan_listed` each write
the corresponding `user_admin_audit` row in the same transaction as the change. The plan's
`commercial_plans.listed_publicly` flag defaults to hidden.

The code-owned documentation lives in `rust/src/public_site_docs.rs`. `DOC_TOPICS` defines the
fixed six-topic vocabulary in navigation order: `quickstart`, `api`, `clients`, `models`, `limits`,
and `troubleshooting`; `DOC_TOPIC_STORAGE` is its compiled static lookup copy. The documentation
is not stored in the database or operator-editable. `public_site_content.rs::PAGE_SLUGS` remains
the separate eight-slug stored-page vocabulary. The router mounts seven exact `GET` paths:
`/site/docs`, `/site/docs/quickstart`, `/site/docs/api`, `/site/docs/clients`,
`/site/docs/models`, `/site/docs/limits`, and `/site/docs/troubleshooting`.

A code-owned topic title never repeats a stored page title. The two vocabularies are visible on
one screen — the navigation lists the stored pages and the card grid lists the topics — so the
stored `quickstart` page (*Quickstart*) and the code-owned quickstart topic (*Endpoint
quickstart*) carry different names. A unit test in `public_site_docs.rs` holds the rule, and an
operator who renames a stored page into a topic title is overriding the operator's own copy.

Visitors find the section through the two landing-page hero links, the always-present Documentation
card and one code-owned card per topic, and the Documentation and Troubleshooting links in the
footer on non-registration pages. The documentation index lists the same topics; each topic page
has a sidebar that marks the current topic. The top-level site navigation remains limited to enabled
stored pages; this milestone adds no Documentation entry there.

`rust/src/server/middleware.rs::is_public_site_path` names the seven documentation paths as exact
literals. A `/site/docs/` prefix rule would admit arbitrary future `/site` routes to the public
bypass. The router mounts the routes only under an operator-public profile, and these paths remain
absent from `is_unconditionally_public`, which cannot express that profile condition. An unknown
topic slug is not a public path and falls through the normal refusal for a nonexistent route; it
does not render a public shell or styled documentation error page.

Public statistics use separate cached repository projections rather than the dashboard rows, and
they come in two windows. The week is aggregated from `usage_rollups` across every key dimension
except the model, buckets by day with `date(bucket_start)`, and uses the busiest-25-model set for
its series. The day keeps the request-backed totals, per-model, and hourly-series projections;
its series query buckets by hour and excludes `__deprecated__`. Neither query accepts a
caller-supplied period, and neither can be widened by a request. The switch defaults off, so an
upgrade publishes no statistics until an administrator enables it. The page now includes a
one-sentence summary, a freshness line naming when figures were generated and stating that the
window cannot be changed by a visitor, and an inline SVG “Traffic by hour” chart stacked by model
across hours that carry traffic. It uses no script, chart library, or third-party asset.

`rust/src/server/dashboard/response.rs::PUBLIC_CSP` gives public HTML a separate policy:
`default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action
'self'; frame-ancestors 'none'`. The console retains its own policy.

The public surface is themed by the console. `rust/src/theme.rs` owns the bundled theme assets
and the projection of a selected theme onto the public roles, so `[dashboard].theme` drives both
surfaces and no second palette can drift from the other. The projection derives each public role
from the console token that already carries it and moves a colour only when it would otherwise
ship unreadable: text, muted text, and the accent clear 4.5:1 against the page, the card, and the
tinted surface; a control boundary clears 3:1 against the page; and the text on a filled button
clears 4.5:1 against that fill. The theme block is emitted after the stylesheet, so it wins over
the embedded defaults, and it declares `color-scheme` rather than deferring to the operating
system's colour preference — that preference was the source of the unreadable dark palette. The
chart's six categorical series are not themed, because a monochrome theme cannot supply six
hue-distinct series; the chart's axis text, grid, and legend take the theme's muted and border
colours.

## Public front door

Under an operator-public deployment profile the instance root is a public surface.
`rust/src/server/public_site.rs::site_front_door` is mounted at `/` by `build_router` on
the operator-public branch, and the apex is mounted exactly once: a closed profile keeps
`overview` there. The handler serves the console overview to a signed-in operator session and
the public landing page to everyone else.

`rust/src/server/middleware.rs::is_public_front_door` is the profile-aware gate. It lets an
anonymous `GET /` reach the handler instead of the sign-in handoff, and it lets a rejected
session reach it too, because a public surface does not depend on session state. The gate is
separate from `is_public_site_path`, which owns the `/site` subtree, and from
`is_unconditionally_public`, which is profile-blind, so neither a `/site` path nor the apex
can leak into a closed instance.

A member session is a visitor at the front door rather than an intruder: the member is served
the public page there and is still refused every console page. The session's own fences still
apply, so a session that must change its password is redirected before the front door answers.

## Self-service registration and recovery

A stranger becomes a member through one path, and it is not the admin's. The
five routes in `rust/src/server/registration.rs` (`/site/register`,
`/site/register/resend`, `/site/verify`, `/site/recover`, `/site/reset`) are
mounted only when the deployment profile is operator-public *and*
`[registration].enabled` is set, so a `local` instance registers no handler
and answers 404 for every one of them. `server/middleware.rs::is_public_site_path`
lets them through `authenticate` before any access state is read; that list is
exact-path and profile-blind on purpose, and the profile gate is the router
mount, not the middleware.

`rust/src/registration.rs` owns the flow and nothing else writes
`pending_registrations` or `email_tokens`. A registration writes the pending
row and an email token in one transaction, commits, and only then spawns the
bounded send (`email::MAIL_CONCURRENCY`), so a cancelled request leaves either
a redeemable pending row or nothing — never a partial user. A `pending_registrations`
row is written even when verification is off and is consumed in the same
transaction that creates the member, because it is the only durable
address-to-member link recovery can follow: the schema has no `users.email`.

The member a registration creates is an ordinary `member`/`active` user with
the default profile assignment and `must_change_password = 0` (the person chose
their own password). The two defects that made the admin creation path
unusable for this are that it sets `must_change_password = 1` and that it
requires an administrator actor. Registration therefore calls
`identity::hash_password` and `identity::transition_to_managed` directly and
writes its own audit rows under the reserved actor `registration`
(`REGISTRATION_ACTOR`). That literal is not a user id and no user may be
created with that name; admin-created members keep their genuine admin actor.

**Tokens.** A raw token is 32 CSPRNG bytes rendered as 64 lowercase hex
characters and exists only in the message and in the handler's stack frame.
Only two derived values are stored: `selector` (the first 16 hex characters,
unique, the lookup key) and `digest` (SHA-256 of the whole token). Redemption
is a single statement that requires `consumed_at IS NULL AND expires_at >
datetime('now')` on the matching selector *and* a digest match, so a replay, an
expired token, a wrong-purpose token, and another user's token all fail without
a side effect. Verification tokens live 24 hours, recovery tokens 60 minutes,
and a resend invalidates the previous token and is refused inside a 60-second
cooldown.

**Recovery** revokes the user's web sessions and personal credentials, bumps
`auth_epoch`, and replaces the password hash in one transaction — the same set
the admin reset performs, reached through a token instead of an administrator.
A recovery token is accepted only for its own purpose; a verification token
presented at `/site/reset` is refused exactly like an unknown selector.

**Enumeration and abuse.** Registration, resend, and recovery answer
identically for a known and an unknown address, and a duplicate username or
address is refused without creating anything. Each unauthenticated route
carries a sessionless double-submit CSRF cookie (`eggpool_public_csrf`,
`HttpOnly`, `SameSite=Lax`, 30-minute lifetime, `Secure` on a secure
transport), compared in constant time; a missing or wrong value is refused and
recorded as `csrf_rejected`. `RegistrationThrottle` bounds each action per
client address in a fixed 15-minute bucket, denies at capacity instead of
evicting another client's entry, and the route answers `429` with
`Retry-After: 900`. Rejections are recorded as `registration_throttled`,
`verification_rejected`, and `recovery_throttled`, which are counts and
categories only: no address, username, or token is stored.

**Recovery scope.** The only address-to-member link is
`pending_registrations.consumed_user_id`, because `users` carries no email
column. Recovery therefore reaches a member who registered themselves, and a
member an administrator created at the console is reset from the console. A
consumed pending row outlives its own `expires_at` for exactly this reason and
retention deletes only rows whose `consumed_at` is still NULL.

**Verification is a stored policy.** `policy_state.registration_verification_required`
is nullable and `NULL` inherits `[registration].verification_required`, so an
operator who toggles nothing gets the configured baseline. The admin page
(`GET /admin/registration`) shows the effective value, the configured value,
the pending count, and a secret-free one-line mail summary, and
`POST /admin/registration` writes one `registration_settings` audit row. It
refuses to turn verification on while no mailer is configured. The stored
override applies to the next registration because `effective_verification` reads
it per call; only the configured baseline and the routes themselves are
restart-required, and the page says exactly that.

## Multi-instance persistence and mutation boundary

In multi mode, every node reads the same PostgreSQL-backed identities,
credentials, browser sessions, and session CSRF digests. Login-failure,
registration-action, and personal-token throttles use shared coordination and
database time; a coordination failure refuses authentication/intake instead
of falling back to a node-local throttle. The registration feature still
requires its public route gates and configured intake path.

Member self-service personal-upstream add/remove operations are refused
before any database or local file write in multi mode. `personal_upstream.rs`
scopes this guard to self-service (`require_self_service: true`). The active
administrator/operator/CLI path uses `require_self_service: false` and may add
or remove a personal upstream in multi mode. Configuration and `.env` secret
files remain operator-managed and must be kept equivalent on every node;
EggPool does not distribute those files or secrets.

## Durable tables

Identity, session, policy, budget, upstream, and security-event tables are additive migrations of the embedded chain:

| Migration | Tables |
|---|---|
| 55 `user_identity` | `users`, `user_credentials`, `user_access_state` |
| 56 `web_sessions` | `web_sessions` |
| 57 `request_attribution` | `users.auth_epoch`, `requests.user_id`, `requests.credential_id`, `requests.auth_epoch`, `requests.principal_kind`, `requests.request_kind`, `requests.parent_proxy_request_id` |
| 58 `model_policy` | `policy_state`, `policy_profiles`, `profile_model_rules`, `user_profile_assignments`, `user_policy_overrides`, `instance_model_denials` |
| 59 `user_budgets` | `user_budget_rules`, `user_budget_reservations`, `user_budget_attempt_usage`, `user_budget_usage`, `user_budget_rule_audit` |
| 60 `user_admin_audit` | `user_admin_audit` |
| 61 `user_budget_enforcement` | enforcement column and worst-case hold/price-provenance columns on the budget tables |
| 62 `instance_budgets` | `instance_budget_rules`, `instance_budget_reservations`, `instance_budget_usage`, `instance_budget_rule_audit` |
| 63 `default_member_profile` | `policy_state.default_member_profile_id` |
| 66 `personal_upstream` | `personal_upstream_grants`, `personal_upstream_bindings` |
| 67 `security_events` | `security_events` |
| 70 `anchored_budget_windows` | `window` CHECK widened on `user_budget_rules`, `user_budget_usage`, `user_budget_rule_audit`, `instance_budget_rules`, `instance_budget_usage`, `instance_budget_rule_audit`; `user_budget_periods`, `instance_budget_periods`; `five_hour_start` and `week_start` on both reservation tables |
| 72 `registration` | `policy_state.registration_verification_required`, `pending_registrations`, `email_tokens` |
| 73 `security_event_registration_codes` | `security_events` rebuilt to add `registration_throttled`, `verification_rejected`, `recovery_throttled` |
| 88 `security_event_payment_codes` | `security_events` rebuilt to add `payment_grant_rejected` and `operator_service` |

Anchored budget windows keep their start in `user_budget_periods` and
`instance_budget_periods` rather than deriving it from the clock. `BudgetWindow`
in `user_budget.rs` is the single vocabulary owner: `day` and `month` are
calendar windows read from SQLite, while `five_hour` and `week` carry an
`anchor_seconds` length. Admission claims a prospective start read-only and
persists it only in `insert_reservation`, so a denied request never opens a
session; `check_retry` reuses the anchors already stored on the reservation and
fails closed when an anchor for a needed window is missing rather than
re-claiming. The persistence statement is guarded by
`WHERE excluded.period_start > …`, so a concurrent or repeated claimant cannot
move a period backwards. Both reservation tables keep their anchors nullable: a
row admitted before v70 has no period for windows that did not exist, and the
projection treats NULL as not applicable, never as an epoch.
`requests.user_id` is a nullable column without a foreign key, so disabling
or removing a local user cannot erase request attribution. Internal semantic
selector rows carry a parent proxy request id and are excluded from logical
user-history queries; `identity::recent_user_requests` uses the
`(user_id, started_at DESC, id DESC)` index, clamps reads to 500 rows, and
returns content-free request facts.

No table stores a plaintext password, a plaintext token, a provider key, a
prompt, a raw body, or a cache key. A personal upstream binding names the
provider, account, and user. The key stays in the operator environment file.
Backups therefore carry identity records and non-recoverable credential
digests only, plus the environment file when the backup includes it.

## Invariants

- Every admitted request retains a trustworthy principal; denial precedes
  upstream dispatch, and aliases, selectors, and cross-protocol requests
  cannot bypass a model restriction.
- Managed access never inherits the public-dashboard or loopback shortcuts.
- A browser mutation that races a revocation, password reset, role change, or
  disablement fails closed at commit time.
- A policy snapshot is immutable for the request that admitted it.
- Downstream user budgets and upstream provider quota remain independent.
- An anchored budget period starts only from an admitted request: a denial
  leaves no period, a retry reuses its request's periods, a request keeps
  counting against the period it was admitted in, and a period never moves
  backwards. Reads never persist or fabricate a period; an expired stored period
  reads as `(not started)` until the next admission opens a new one. Usage rows
  are keyed by `window_start`, so one period is shared per user and window (and
  per window at instance scope) rather than per rule scope.
- A personal upstream account is selectable only by its owner. No binding
  means the account stays shared. The instance grant defaults to deny and
  does not change routing. Disabling a user withdraws that user's active
  bindings in the same transaction; enabling the user does not restore them.
  Changing a grant does not withdraw a binding.
- The single SQLite connection/gate/worker, WAL/NORMAL, the generation lease
  model, and the publication/finalization ownership are unchanged by this
  subsystem.
