# ADR-0018: The public front door of an operator-public instance

Status: accepted

Date: 2026-12-03

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (operator-public profiles; unchanged by this record)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (public site content and stats; unchanged by this record)

## Context

M005 gave an operator-public instance a public site under `/site`, and M015
gave it eight fixed pages, a console editor, and a disclosure-safe stats
projection. The public surface is mounted only under an operator-public
deployment profile, and `server/middleware.rs::authenticate` returns early for
a public path before the access-state read.

The instance root is a different surface. `rust/src/server/mod.rs::build_router`
mounts `/` at the dashboard overview, and `server/middleware.rs::authenticate`
hands an anonymous browser GET on `/` to the sign-in handoff, a 303 to
`/login`. Under a closed profile that is the only correct answer, because the
root is the operator console.

Under an operator-public profile it is not. A public instance whose own front
door answers with a login form presents itself as an operator console to
everybody, including the people it was published for, and an operator who
wants to look at the site as a visitor sees a login page. The public pages
exist and are reachable, but nothing points a visitor at them.

Operator direction on 2026-12-03 asked for exactly this: make the running
instance public so the public-facing pages can be inspected without the login.

Three constraints shape the answer.

**The console must stay where an operator expects it.** The dashboard's
navigation is a shared constant whose first entry is the overview at `/`
(`rust/src/server/dashboard/render/layout.rs`), it is consumed by the shared
layout that every dashboard page renders through, and the frozen
dashboard-parity oracle in `scripts/dashboard_parity/_shared.py` expects
`/` to be the "Overview" page under the `local` profile.

**The gate must stay profile-aware.** `is_unconditionally_public` in
`rust/src/server/middleware.rs` takes no state and therefore cannot express
"this path is public only under an operator-public profile". `/site` is
deliberately absent from it for exactly that reason, and the front door has
the same shape of requirement.

**A closed instance must not change.** `local` is the default and the
canonical posture. Nothing in this record may alter it.

## Decision drivers

- A public instance must be inspectable at its own front door without a
  credential; otherwise the public surface is a set of URLs nobody is sent to.
- An operator must not lose the console, and must not have to learn a second
  URL for it.
- `local` must not change by one byte of behaviour.
- The gate must be profile-aware, and must not be folded into the profile-blind
  unconditional-public list or into the `/site` path predicate.
- No configuration leaf, no migration, and no stored state: the deployment
  profile is the switch, exactly as M005 decided.
- A public surface must not depend on session state, including the state of a
  cookie the visitor carries.
- The page rendered at the front door must be the same page the site serves,
  not a second rendering of it.

## Considered options

### Option A - Keep the console at the apex and point visitors at `/site`

Leave the root exactly as it is and treat the public site as a destination
reached from a link elsewhere.

It satisfies every invariant and changes nothing. It does not satisfy the
direction that started this work: the front door of a public instance still
answers with a login form, and the operator still cannot look at the site as a
visitor would.

### Option B - Move the console to a second path under an operator-public profile

Make `/` the public site and mount the console somewhere else, for example
`/admin`.

The navigation constant would have to become profile-dependent, which reaches
every dashboard page that renders the shared layout, and the dashboard-parity
oracle pins `/` to the overview page. It also splits one surface into two
URLs with two names, and the second name becomes a second thing to document,
guard, and keep unguessable. The cost is paid across the console to serve the
public side.

### Option C - Serve the public site at the apex to a visitor and keep the console at the apex for an operator

Under an operator-public profile, the apex answers with the public landing
page for a visitor who is not a signed-in operator, and with the dashboard
overview for a signed-in operator session. A closed profile keeps the console
at the apex and hands an anonymous browser to the sign-in page.

The console keeps its URL, the navigation stays a constant, and the parity
oracle is untouched because it runs under `local`. The cost is that one path
answers with two different documents, which is why the decision below names
the rule explicitly rather than leaving it to the handler.

### Option D - Rewrite the request URI inside the authentication middleware

Serve the public page by rewriting `/` to `/site` in `authenticate` and
letting the router match the rewritten path.

This does not work. `build_router` applies `authenticate` with
`Router::layer`, and axum's own documentation for that method states that
middleware added this way runs *after* routing and cannot be used to rewrite
the request URI; the route is already chosen when the middleware runs. The
apex has to be a mounted handler, not a rewritten path.

## Decision

1. **The apex is a public surface under an operator-public profile.** A visitor
   who is not a signed-in operator is served the public landing page at `/`.
   No sign-in handoff, no refusal, and no cookie.

2. **A signed-in operator keeps the console at the apex.** The dashboard
   overview is rendered at `/` for an operator session, with the same query
   parameters the console page has always accepted, so `/?period=7d` still
   means what it meant.

3. **A closed profile is unchanged.** `local` keeps the console at the apex,
   keeps the sign-in handoff for an anonymous browser, and mounts no public
   front door.

4. **The gate is profile-aware and separate.** `rust/src/server/middleware.rs`
   owns `is_public_front_door`, which requires an operator-public profile and
   the exact path `/`. It does not enter `is_unconditionally_public`, which is
   profile-blind, and it is not folded into `is_public_site_path`, which owns
   the `/site` subtree.

5. **The apex is mounted exactly once.** `build_router` mounts the front door
   on the operator-public branch and the console on the closed branch, and the
   two branches are mutually exclusive.

6. **A member session is a visitor at the apex, not an intruder.** The member
   is served the public page there and is still refused every console page.
   The front door exposes no administrative surface to a member.

7. **The session's own fences still apply.** A session that must change its
   password is redirected before the front door answers, and the transport and
   origin checks that govern a browser session are unchanged. The front door
   relaxes only the credential requirement, never a session's own conditions.

8. **A rejected session reaches the apex rather than a refusal.** A visitor
   carrying a stale or forged session cookie is still a visitor, so the
   credential is refused and recorded, and the public page is served.

9. **No configuration leaf, no migration, and no stored state.** The deployment
   profile is the switch, exactly as M005 decided for the public site.

10. **The front door renders the public site, not a second copy of it.** The
    page served at `/` is the page served at `/site`, produced by the same
    renderer.

## Consequences

### Positive

- A public instance can be inspected, by an operator and by anyone else,
  without a credential and without a second URL.
- The console keeps its address, its navigation, and its query semantics.
- The change is contained in one handler, one middleware predicate, and one
  router branch; no storage, configuration, or protocol moved.

### Negative

- One path answers with two documents. The rule is stated in clause 1 and
  clause 2, enforced in one handler, and guarded by a tooling test, but a
  reader of `/` can no longer assume the console.
- The apex under an operator-public profile is reachable by any anonymous
  client, so it inherits the public site's exposure. That is the point of the
  change, and it is why the public site is a bounded content surface and not a
  CMS.

### Neutral or deferred

- The sign-in handoff, the member refusal, the transport gate, and the origin
  gate are unchanged for every path other than the apex.
- A caller-selected console path, a second public URL, and an operator switch
  that turns the front door off are all deferred; the deployment profile is
  the only switch.

## Compatibility and migration

No storage migration, no configuration leaf, no protocol change, and no change
to any inference or billing surface. The public pages, their routes, and their
content are unchanged; the apex gains one more way to reach the landing page.
A closed instance is behaviourally identical, including the 303 to `/login` for
an anonymous browser at `/`.

## Security and reliability implications

The front door grants no new capability: the public site it serves is already
unauthenticated under the same profile, and the console it also serves stays
behind the session, the administrator role check, the password-change fence,
the transport gate, and the origin gate. The member fence is bypassed for the
apex only, and only because the apex renders the public page there.

The anonymous apex performs the same bounded reads the public pages already
perform: the stored state and page content. It adds no unbounded read, no
per-request allocation beyond the page itself, and no shared mutable state.

The rejected-session path records the same security event it recorded before
and then serves the public page, so a forged cookie is visible to the
operator's event log without turning a public page into a refusal.

## Verification

- `rust/tests/public_site.rs` proves, at the HTTP level: the apex serves the
  public landing page to an anonymous visitor under an operator-public profile;
  the apex serves the dashboard overview to a signed-in operator session; a
  member session is served the public page at the apex and is still refused a
  console page; and a closed profile keeps the console at the apex and hands
  an anonymous browser to `/login`.
- `tests/tooling/test_public_front_door.py` proves the gate stays
  profile-aware, stays out of the profile-blind lists, precedes the sign-in
  handoff, is mounted once per mutually exclusive branch, and is documented in
  the route topology.

## Supersession

None.
