# Public Deployment Milestone 16 — The public front door of an operator-public instance

Status: implemented

Repository baseline: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus the
uncommitted M012, M014, and M015 change set on branch
`feat/routing-exposure-provider-family-correction`.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-16--the-public-front-door-of-an-operator-public-instance`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0018-public-front-door-for-operator-public-instances.md`
  (accepted; this plan implements it as written)
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (operator-public profiles; unchanged)

Primary class: capability

## 1. Objective

An operator running an operator-public instance can open the instance root in a
browser and see the public site, with no sign-in, while the dashboard console
stays at the same path for a signed-in operator session. A `local` instance
is unchanged.

## 2. Why this milestone is ready

M005 (public site surface) and M015 (console-editable public site and public
stats) are closed, so the public site, its eight pages, the profile gate, and
the branding snapshot exist. ADR-0018 is accepted, so the front-door rule, the
profile-aware gate, the member treatment, and the no-configuration decision
are settled. No hard dependency is open; M011 and M013 are soft and change no
fact this plan reads.

## 3. Current implementation evidence

- `rust/src/server/mod.rs::build_router` mounted `/` at the dashboard
  `overview` inside the `if dashboard` block, and mounted the `/site` group
  separately inside the operator-public branch.
- `rust/src/server/middleware.rs::authenticate` ended an anonymous browser
  GET on `/` with the sign-in handoff, a 303 to `/login`, because
  `html_navigation_page("/")` is true and `sign_in_handoff_applies` covers
  the access states `admin_initialized` and `managed`.
- `rust/src/server/middleware.rs::is_public_site_path` owned the `/site`
  subtree and the five registration literals; `is_unconditionally_public` was
  profile-blind and carried `/v1/healthz`, `/v1/readyz`, `/static/*`, and
  `/login`.
- `rust/src/server/dashboard/render/layout.rs` held a shared navigation
  constant whose first entry is the overview at `/`, consumed by the shared
  layout every dashboard page renders through.
- `scripts/dashboard_parity/_shared.py` pinned `/` to the "Overview" page
  route, and the parity harness runs under `local` because its fixture
  configuration has no `[deployment]` section.
- `rust/tests/public_site.rs::the_public_page_is_unauthenticated_but_the_early_return_is_path_scoped`
  asserted that an anonymous GET on `/` under an operator-public profile was
  not a 200.
- No public page read an unbounded amount of state: M015's closure relaxed the
  M005 property to one bounded singleton-plus-pages read per request.

## 4. Invariants that must not regress

- `local` is unchanged: the console keeps the apex, an anonymous browser is
  handed to the sign-in page, and no public page is served.
- The public site stays out of `is_unconditionally_public`, and the front
  door stays out of it too.
- The public site stays behind the operator-public profile check, before the
  access-state read.
- The console keeps its navigation, its query semantics, and its session,
  transport, origin, and password-change fences.
- A member is refused every administrative path; the front door exposes no
  administrative surface to a member.
- No credential, prompt, raw body, cache key, or request identity enters a
  row, a log, a diagnostic, or a public page.
- The nine `[public_site]` configuration leaves stay restart-required, and no
  configuration leaf is added.
- Migrations stay append-only; this milestone adds none.

## 5. Scope

### In scope

- A profile-aware front-door gate in the authentication middleware.
- A front-door handler that renders the public landing page for a visitor and
  the dashboard overview for a signed-in operator session.
- A router that mounts the apex exactly once, on mutually exclusive branches.
- A member session treated as a visitor at the apex.
- HTTP-level tests, a tooling guard, and the documentation of the rule.

### Explicitly out of scope

- Moving the console to a second path, a profile-dependent navigation
  constant, or any change to the dashboard-parity oracle.
- A second public URL, a public alias of the console, or an operator switch
  that turns the front door off.
- Any change to the `/site` routes, the page vocabulary, the content store,
  the stats projection, or the registration surface.
- Any change to a `local` instance, to the inference surface, or to the
  billing surface.

## 6. Required production changes

- `rust/src/server/middleware.rs`: add `is_public_front_door(path, method,
  server)`, which requires an operator-public profile and the exact path
  `/`. Use it in three places inside `authenticate`: the no-session branch
  (the front door reaches the handler instead of the sign-in handoff), the
  rejected-session branch (the credential is refused and recorded, and the
  public page is still served), and the member fence (a member is a visitor at
  the apex). Add the matching exemption to `requires_auth` so the predicate
  stays honest about the apex needing no credential.
- `rust/src/server/public_site.rs`: add `site_front_door`, which renders
  the dashboard overview for an operator session and the public landing page
  otherwise.
- `rust/src/server/dashboard/routes.rs`: split `overview` into the
  extractor-bearing handler and `overview_page(state, query)`, so the front
  door can render the console with the query parameters it already accepted.
- `rust/src/server/mod.rs`: mount the apex on the operator-public branch and
  the console on the closed branch, never both.

No storage, configuration, protocol, or reload-policy change.

## 7. Ordered work packages

### Work package A — The profile-aware gate

Intent: decide, from state, whether a request addresses the apex of a public
instance.

Required changes: add `is_public_front_door` to
`rust/src/server/middleware.rs`, outside `is_unconditionally_public` and
outside `is_public_site_path`.

Acceptance evidence: the gate requires
`deployment_profile.is_operator_public()` and the exact path `/`;
`tests/tooling/test_public_front_door.py` asserts both and asserts that the
apex is absent from the profile-blind list and from the `/site` predicate.

### Work package B — The front-door handler

Intent: one handler that answers the apex with the surface the caller is
entitled to.

Required changes: add `site_front_door` to `rust/src/server/public_site.rs`;
render `overview_page` for an operator session when the dashboard is
enabled, and the public landing page otherwise.

Acceptance evidence: `rust/tests/public_site.rs` proves the public landing
page for an anonymous visitor and the dashboard overview for an operator
session at the same path.

### Work package C — The router

Intent: mount the apex exactly once.

Required changes: in `build_router`, move the `/` mount out of the
dashboard block and into two mutually exclusive branches.

Acceptance evidence: the tooling guard asserts the two mounts and their
exclusive `if`/`else` structure; the workspace builds and the router
panics on a duplicate route, so a double mount fails loudly.

### Work package D — The session treatment

Intent: keep the session's own fences and give a member and a rejected
session the public surface rather than a refusal that surprises them.

Required changes: the rejected-session branch records the security event and
serves the public page; the member fence is bypassed for the apex only.

Acceptance evidence: `rust/tests/public_site.rs` proves that a member
session is served the public page at the apex and is still refused
`/accounts`, and that a closed profile still answers the anonymous apex with
a 303 to `/login`.

### Work package E — Guards and documentation

Intent: keep the rule from drifting.

Required changes: add `tests/tooling/test_public_front_door.py`; update
`architecture/overview.md` (route topology), `AGENTS.md`, `docs/deployment.md`,
`docs/api-reference.md`, `CHANGELOG.md`, and
`architecture/deep-dive-on-prem-user-access.md`.

Acceptance evidence: the tooling suite passes; the route-topology census
still covers every registered route.

## 8. Failure, cancellation, restart, contention semantics

The change is request-local and holds no state. A request that reaches the
front door reads the same bounded public content the `/site` pages read, so
the concurrent-reader behaviour is the public site's existing behaviour. No
lock, no reservation, and no shared mutable state is introduced. A restart
rebuilds the router from the same validated configuration, so the profile gate
and the mount are decided together. Nothing is cancellable or resumable
because nothing is persisted.

## 9. Compatibility and migration

No migration, no configuration leaf, no protocol change. `local` is
behaviourally identical, including the sign-in handoff for an anonymous browser
at the apex. The public pages, their routes, their content, and the console are
unchanged; the apex gains one more way to reach the landing page.

## 10. Required tests

- `rust/tests/public_site.rs`: the front door serves the console to an
  operator and the site to a visitor; a member session reaches the public
  front door and is still refused a console page; a closed profile keeps the
  console at the front door. The existing
  `the_public_page_is_unauthenticated_but_the_early_return_is_path_scoped`
  test is corrected: its assertion that the apex is not a 200 was true for the
  old contract and is false for this one, so it now asserts the apex is public
  and that another console path is still refused.
- `tests/tooling/test_public_front_door.py`: the gate is profile-aware, stays
  out of the profile-blind lists, precedes the sign-in handoff, is mounted
  once per mutually exclusive branch, and is documented.
- The whole workspace suite and the whole tooling suite, because the
  middleware is shared by every path.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
```

## 12. Documentation updates

- `architecture/overview.md`: the route-topology paragraph names the front
  door and its two surfaces.
- `AGENTS.md`: the front door is a third, separate gate.
- `docs/deployment.md`: the public site section states the front-door rule.
- `docs/api-reference.md`: the dashboard section states the front-door rule.
- `architecture/deep-dive-on-prem-user-access.md`: a public front door
  section owning the gate, the handler, and the session treatment.
- `CHANGELOG.md`: the change is listed under Unreleased.

## 13. Acceptance criteria

- Under an operator-public profile, an anonymous `GET /` returns the public
  landing page, with no redirect to the sign-in page and no cookie.
- Under an operator-public profile, a signed-in operator session at `GET /`
  returns the dashboard overview, including its query parameters.
- Under an operator-public profile, a member session at `GET /` returns the
  public landing page and is still refused an administrative page.
- Under a closed profile, an anonymous `GET /` still returns the sign-in
  handoff and a signed-in operator session still returns the dashboard.
- The apex is mounted exactly once, and the gate never enters the
  profile-blind unconditional-public list.

## 14. Stop conditions

Stop and report rather than improvise when: the console would have to move to a
second path, the profile-blind list would have to grow, a closed instance
would change, a member would gain an administrative surface, or the change
would need a configuration leaf, a migration, or a new public URL.

## 15. Closure evidence required

The HTTP-level results for all four cases above, the focused and whole
workspace test results, the tooling suite result, the no-default-features
check and lint results, and a live instance observation on an operator-public
profile showing the anonymous apex serving the public site and the operator
apex serving the console.

## 16. Handoff notes

Rust tests run serial. The change touches the shared authentication
middleware, so the whole workspace suite is required rather than the focused
target alone. The live observation needs a throwaway operator-public instance
with an isolated home and configuration directory; the in-app browser cannot
sign in to the console because its form post carries neither `Origin` nor
`Referer`, so the console side is observed over HTTP.
