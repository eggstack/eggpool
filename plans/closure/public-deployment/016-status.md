# Public Deployment Milestone 16 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/016-public-front-door-for-operator-public-instances.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-16--the-public-front-door-of-an-operator-public-instance`

Repository baseline reviewed: `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus the
uncommitted M012, M014, and M015 change set on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- None. The work is uncommitted on the working tree at the baseline above, as
  the preceding M015 change set is. No commit was requested for this
  milestone.

## 1. Executive finding

The capability is complete and is proven at three levels: at the HTTP level
in `rust/tests/public_site.rs`, at the source level in
`tests/tooling/test_public_front_door.py`, and on a live operator-public
instance where an anonymous browser is served the public site at the instance
root and a signed-in operator session is served the dashboard overview at the
same path. The closed-profile behaviour is unchanged and is proven both by the
HTTP tests and by a live `local`-profile instance running this same binary:
its anonymous apex still answers 303 to `/login`, its public paths are still
not mounted, and a signed-in operator session still receives the overview.

This milestone does not claim: that the public site is a CMS, that the apex is
a second public URL, that an operator can move the console elsewhere, or that
the front door can be switched off independently of the deployment profile.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| An anonymous visitor is served the public site at the apex under an operator-public profile | `the_front_door_serves_the_console_to_an_operator_and_the_site_to_a_visitor` in `rust/tests/public_site.rs`; live `GET /` on `127.0.0.1:11877` returning the public home page with the site navigation and no password field | pass | The page is the one `/site` serves, rendered by the same renderer. |
| A signed-in operator session keeps the console at the apex | The same test, then `GET /` with an operator session cookie returning `<title>Overview</title>` and the dashboard shell | pass | The live console page carries `id="dashboard-content"`. |
| A member session is served the public page and is still refused a console page | `a_member_session_reaches_the_public_front_door` in `rust/tests/public_site.rs` | pass | The member is served the public page at the apex and refused at `/accounts`. |
| A closed profile keeps the console at the apex and hands an anonymous browser to the sign-in page | `a_closed_profile_keeps_the_console_at_the_front_door` in `rust/tests/public_site.rs` | pass | The anonymous apex answers 303 with `Location: /login`; the operator session still receives the overview. |
| The gate is profile-aware and separate from the profile-blind lists | `is_public_front_door` in `rust/src/server/middleware.rs`; `test_the_front_door_gate_is_profile_aware` and `test_the_front_door_stays_out_of_the_profile_blind_lists` in `tests/tooling/test_public_front_door.py` | pass | The apex is absent from `is_unconditionally_public` and from `is_public_site_path`. |
| The apex is mounted exactly once, on mutually exclusive branches | The router in `rust/src/server/mod.rs`; `test_the_router_mounts_the_apex_exactly_once` in the tooling guard | pass | The guard asserts the two mounts and their exclusive `if`/`else` structure. |
| The anonymous apex skips the sign-in handoff | The gate call precedes `sign_in_handoff_applies` in `authenticate`; `test_an_anonymous_front_door_skips_the_sign_in_handoff` | pass | The live apex answers 200, not 303. |
| A rejected session still reaches the public page | The rejected-session branch in `authenticate`; a live request with `Cookie: eggpool_session=deadbeef_00` at the apex returning 200 with the public page, and the same cookie at `/accounts` returning 401 | pass | The credential is refused and recorded, and the public page is still served. |
| The console's own fences are unchanged | The password-change fence, the transport gate, and the origin gate are untouched in `authenticate`; the whole workspace suite passes | pass | No fence was relaxed for the apex; only the credential requirement was. |
| `local` is unchanged | The closed-profile test; the unchanged `on_prem_admin_ui`, `on_prem_sessions`, and `deployment_profile` targets; the dashboard-parity tooling test | pass | The parity oracle runs under `local` and is byte-identical. |
| The route topology documents the front door | `architecture/overview.md`; `test_route_topology_covers_every_registered_route` and the new guard's topology check | pass | No route was added, so the census set is unchanged. |
| No configuration leaf, migration, or stored state | The change touches no configuration, no migration, and no table | pass | The deployment profile remains the only switch. |

## 3. Production implementation evidence

- `rust/src/server/middleware.rs`: `is_public_front_door(path, method, server)`
  requires an operator-public profile and the exact path `/`. It is consulted
  in three places inside `authenticate`: the no-session branch (the apex
  reaches the handler instead of the sign-in handoff), the rejected-session
  branch (the credential is refused and recorded, and the public page is still
  served), and the member fence (a member is a visitor at the apex).
  `requires_auth` gained the matching exemption so the predicate stays honest
  that the apex needs no credential. The apex appears in neither
  `is_unconditionally_public` nor `is_public_site_path`.
- `rust/src/server/public_site.rs`: `site_front_door` renders
  `overview_page` for an operator session when the dashboard is enabled and
  the public landing page otherwise.
- `rust/src/server/dashboard/routes.rs`: `overview` now delegates to
  `overview_page(state, query)`, so the front door renders the console with
  the query parameters the console page already accepted.
- `rust/src/server/mod.rs`: the `/` mount moved out of the dashboard block
  into two mutually exclusive branches, the front door under an operator-public
  profile and the console under a closed profile.
- `rust/tests/public_site.rs`: three new HTTP-level tests, and one corrected
  assertion. The corrected assertion is a deliberate contract change, not a
  relaxation: `the_public_page_is_unauthenticated_but_the_early_return_is_path_scoped`
  previously asserted that the apex was not a 200 under an operator-public
  profile, which was true for the old contract. It now asserts that the apex
  is public and that another console path is still refused, which is the
  intent the old assertion was reaching for.

Implemented, not merely planned: every row above is backed by a passing test
or a live observation. No part of this milestone is planned-but-absent.

## 4. Verification executed

### Commands run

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

### Results

All commands ran locally in the worktree at the baseline above; none was
skipped.

- `cargo fmt --all -- --check`: exit 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0, no
  warnings.
- `cargo check --workspace --all-targets --no-default-features`: exit 0.
- `cargo clippy --workspace --all-targets --no-default-features -- -D
  warnings`: exit 0, no warnings.
- `cargo test --workspace --all-targets -- --test-threads=1`: exit 0. 107
  targets reported `test result: ok`, 0 failed, 0 ignored.
- `cargo test --test public_site -- --test-threads=1`: exit 0, 29 passed,
  0 failed. The target held 26 tests before this milestone.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: exit 0, 321
  passed, 1 skipped. The suite held 315 passed and 1 skipped before this
  milestone; the six new checks are the front-door guard.
- `uv run python scripts/validate_release_docs.py`: exit 0, `status: pass`,
  7 documents checked.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0, 84 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/`: exit 0, all checks passed.
- `uv run pyright scripts/`: exit 0, 0 errors.

CI parity is claimed for the commands CI runs; the CI workflow itself was not
executed here.

### Live instance observation

A throwaway operator-public instance was rebuilt with the changed binary and
restarted on `127.0.0.1:11877` with an isolated home and configuration
directory (`artifacts/m015-visual/`, untracked). Its profile is
`public-invited`.

| Observation | Result |
|---|---|
| Anonymous `GET /` | 200, the public home page (title "One endpoint for every model you use"), no `Set-Cookie`, CSP `frame-ancestors 'none'; base-uri 'none'; form-action 'self'` |
| Anonymous `GET /site`, `/site/stats` | 200 |
| Anonymous `GET /accounts` | 303 with `Location: /login` |
| Anonymous `GET /login` | 200 |
| `POST /login` with the operator credential and an `Origin` header | 303 to `/account`, setting `eggpool_session` and `eggpool_csrf` |
| Operator session `GET /` | 200, the dashboard overview (`<title>Overview</title>`, `id="dashboard-content"`) |
| Operator session `GET /accounts` | 200 |
| Stale session cookie `GET /` | 200, the public home page |
| Stale session cookie `GET /accounts` | 401 |

A second instance, a `local`-profile one on `127.0.0.1:11878` with its own
isolated home and configuration directory (`artifacts/m015-visual/local/`,
untracked), was started from the same rebuilt binary and probed for the
closed-profile counterpart:

| Observation | Result |
|---|---|
| Anonymous `GET /` | 303 with `Location: /login` |
| Anonymous `GET /site` and `/site/stats` | 401 (the paths are not mounted under a closed profile) |
| Anonymous `GET /accounts` | 303 with `Location: /login` |
| Operator session `GET /` | 200, the dashboard overview (`<title>Overview</title>`) |

In the in-app browser, the front door rendered the public home page with the
site navigation (Service statistics, Plans and pricing, About this deployment,
Frequently asked questions, Terms of use, Privacy, Quickstart), a "Sign in"
control, and no password field; all eight public pages rendered their own
titles.

The console was not signed into through the in-app browser, because that
browser's form post carries neither `Origin` nor `Referer` and the server
refuses a cross-origin sign-in. That is a browser-provider property, not a
property of this milestone; the console side was verified over HTTP with a
session cookie instead.

## 5. Invariant review

- `local` is unchanged: the console keeps the apex, an anonymous browser is
  handed to the sign-in page, and no public page is served. The closed-profile
  test proves it, and a live `local`-profile instance running this same binary
  answers 303 to `/login` at the apex, refuses `/site` with 401, and serves
  the overview to a signed-in operator session.
- The public site stays out of `is_unconditionally_public` and behind the
  operator-public profile check before the access-state read: unchanged, and
  the existing tooling guard for it still passes.
- The console keeps its navigation, its query semantics, and its session,
  transport, origin, and password-change fences: the navigation constant was
  not touched, the console's query parameters still reach the overview through
  `overview_page(state, query)`, and no fence was relaxed.
- A member is refused every administrative path: the new test proves the
  member is refused at `/accounts` while being served the public page at the
  apex.
- No credential, prompt, raw body, cache key, or request identity entered a
  row, a log, a diagnostic, or a public page: the change writes nothing.
- The nine `[public_site]` leaves stay restart-required and no leaf was
  added: the change touches no configuration.
- Migrations stay append-only: none was added, and the count stays at 79.

## 6. Failure and recovery review

- The change holds no state, so there is no duplicate delivery, no partial
  persistence, and nothing to recover. A restart rebuilds the router from the
  same validated configuration, so the profile gate and the mount are decided
  together and cannot disagree.
- No new lock, no reservation, and no shared mutable state: the anonymous
  apex performs the same bounded content reads the `/site` pages already
  performed.
- Cancellation is unaffected: the handler reads and renders.
- Malformed input is unaffected: the apex parses the same query the console
  page parses.
- The one behaviour worth naming: an anonymous request to the apex under an
  operator-public profile no longer produces the sign-in handoff, so a
  deployment that relied on the apex redirecting an unauthenticated browser to
  `/login` now serves the public landing page there. That is the milestone's
  stated purpose, and the console remains behind the session.

## 7. Migration and compatibility review

No schema migration, no configuration leaf, no protocol change, and no
change to any inference, billing, or public-page surface. The public pages
and their routes are unchanged; the apex gains one more way to reach the
landing page. A closed instance is behaviourally identical, including the 303
to `/login` for an anonymous browser at the apex.

## 8. Security review

The apex grants no new capability. The page it serves to a visitor is
already unauthenticated under the same profile, and the console it also serves
stays behind the session, the administrator role check, the password-change
fence, the transport gate, and the origin gate. The member fence is bypassed
for the apex only, and only because the apex renders the public page there; a
member remains refused at every administrative path, which the new test
proves.

The rejected-session path records the same `SessionRejected` security event
as before and then serves the public page, so a forged cookie stays visible in
the operator's event log without turning a public page into a refusal. The
anonymous apex sets no cookie and carries no identity.

The front door does widen one exposure deliberately: the instance root of an
operator-public profile is now reachable by any anonymous client. That is the
milestone's purpose, and the surface behind it is the bounded public content
surface that ADR-0017 defined, not an administrative surface.

## 9. Documentation and operations

Updated: `architecture/overview.md` (route topology), `AGENTS.md` (the
front door as a third, separate gate), `docs/deployment.md` (the front-door
rule), `docs/api-reference.md` (the front-door rule),
`architecture/deep-dive-on-prem-user-access.md` (a public front door
section), and `CHANGELOG.md` (the change under Unreleased).

Guards added: `tests/tooling/test_public_front_door.py` (six checks).
Guards unchanged and still passing: the public-site surface guard, the
registration-surface guard, the architecture census, and the dashboard-parity
projection.

Operations: no new configuration, no migration to apply, no new command, and
no diagnostic. The operator observes the change by opening the instance root
in a browser.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The apex parses the console's query string with the same extractor as the console page, so a malformed query string is rejected the same way the console rejects it rather than the way the other public pages ignore it. | A visitor who hand-edits a malformed query string at the apex sees a rejection instead of the public page. | Optional: a lenient query extractor for the apex. Not required for this milestone, and not started. |
| low | The in-app browser cannot sign in to the console because its form post carries no provenance headers. | The console cannot be exercised through that browser provider; it was verified over HTTP instead. | None for the runtime. A browser-provider property. |

No critical, high, or medium findings are open.

## 11. Roadmap disposition

Milestone closed. The next dependency may proceed: nothing in this roadmap
waits on the front door, and the front door waits on nothing beyond the closed
M005 public-site surface and the accepted ADR-0018.

## 12. Registry updates

- `plans/registry.md`: the public-deployment subsystem row stays
  `closing` with M016 named as closed, a new M016 row is added to the
  milestone table, and a dated closure-audit paragraph is added.
- `plans/subsystems/public-deployment-roadmap.md`: Milestone 16 is added
  with its class, objective, dependencies, deliverable boundary, exit
  conditions, and identifier; the milestone status table gains a row for 16.
