# Public Deployment Milestone 054 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/054-the-member-surface-is-the-public-product.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-54--the-member-surface-is-the-public-product`

Repository baseline reviewed: `526bc67d` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `02f5b0b1` — the implementation commit for M054: it carried the member
  surface module, the profile-aware sign-in and member pages, the public
  navigation and the member navigation in the code-owned stylesheet, the
  console's own link-colour and navigation fixes, the focused Rust target,
  the tooling guard, this closure record, the roadmap rows, the registry
  rows, and the documentation. The change set was created from `526bc67d` on
  branch `feat/routing-exposure-provider-family-correction`. The untracked
  capture tree and `mock.pid` are development artefacts and are not part of
  the change set.

## 1. Executive finding

Milestone 054 is closed. An operator-public instance had two products that
met at the sign-in boundary. The public site was server-rendered from the
public design system, carried the operator's brand, and answered every
anonymous visitor. The console was the operator's tool: a monospace, dense,
operator-styled application. A member of that instance was served neither.
The member signed in at a bare panel with no brand and no route back to the
site, and landed in the console, under a top bar whose wordmark still read
"EggPool" even when the operator had named the instance something else.

The review also found that the member's own features worked but were not
reachable. The console stylesheet hides its navigation below 761 pixels and
the member console had no burger and no script, so a member on a phone lost
the navigation entirely. The console stylesheet had no default rule for an
anchor, so every in-content link outside the console's own styled links fell
back to the browser's blue, which is about 2.1:1 against the dark bundled
themes. The account page's credential note was keyed on the presence of the
session's request token, so a note that says a credential is "displayed only
once" was rendered on every single page load. And the sign-in page offered
neither a registration path nor a recovery path, so a visitor who had
arrived to create an account had to know a route to ask for one.

All of that is fixed. The sign-in page is now part of the public product: it
carries the operator's brand, the public navigation, and the intake paths
the instance actually serves. The member's own pages are rendered in the
public design language, with the public brand, the public navigation, a
member navigation that scrolls rather than wrapping, a route back to the
public site, and a sign-out action. The member's landing page became the
member's overview, which states the member's own models, credentials, usage,
and remaining allowance. The console's own defects were repaired: the
default anchor rule takes the theme's own link token, the console's member
pages gained the navigation burger that reveals their navigation, and the
credential note became a standing statement of the one-time rule.

Two gates were repaired rather than waived, and both are recorded in
section 4: the public sign-in page was still served under the console's
content security policy, and the change to the console stylesheet broke
two hash locks in the asset manifests.

The refinement is presentation, and it is bounded by two decisions already
accepted. ADR-0019 keeps the public surface and the console distinct, so an
administrator keeps the console on every member route and a closed instance
keeps the console member surface unchanged. ADR-0028 keeps the public
surface free of a client program, so the member surface is script-free and
is served under the public content security policy. No route, query
parameter, figure, stored value, migration, palette role, font, or program
changed, and the operator console's own pages are untouched.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The sign-in page carries the operator's brand | rust/src/server/member_surface.rs:108 | pass | The sign-in document renders through the same shell as the member pages, so it carries the brand, the sprite, and the public navigation. |
| The sign-in page offers the intake paths the instance serves | rust/src/server/member_surface.rs:134 | pass | Registration and recovery appear when self-service registration is on, and the invitation path appears when invitations are on. An instance that serves neither offers neither. |
| The sign-in page is served under the public content security policy | rust/src/server/auth.rs:846 | pass | The response is profile-aware: an operator-public instance serves the public policy, and a closed instance keeps the console's. |
| The member pages carry the public stylesheet and the projected palette | rust/src/server/member_surface.rs:86 | pass | The member document renders the code-owned stylesheet and the site's projected palette. |
| A member page never loads the console stylesheet | rust/tests/public_member_surface.rs:455 | pass | Every member route was fetched and asserted free of the console stylesheet and of any client program. |
| The member pages carry the public navigation and a route back to the site | rust/src/server/public_site.rs:1381 | pass | The public navigation row is rendered by the public site's own helper, so the member sees the visitor's navigation. |
| The member navigation is reachable at a phone width | rust/src/public_site.rs:132 | pass | The member row is one scrolling row, and the captured phone widths show every destination reachable. |
| The member pages carry the operator's brand and the member's name | rust/src/server/member_surface.rs:181 | pass | The shell carries the brand, the tagline, the sprite or the stored logo, and the signed-in member's name. |
| One gate owns the member-surface decision | rust/src/server/member_surface.rs:59 | pass | The profile and the role are decided in one function, and both the auth layer and the dashboard layer call it. |
| An administrator keeps the console | rust/tests/public_member_surface.rs:509 | pass | The operator must not lose the console's navigation, so the role decides as well as the profile. |
| A closed instance keeps the console member surface | rust/tests/public_member_surface.rs:534 | pass | A `local` instance mounts no public surface, so its member pages are behaviourally identical. |
| The member's landing page became the member's overview | rust/src/server/auth.rs:232 | pass | The sign-in redirect lands on the overview, which is the member surface's own first page. |
| The overview states the member's own figures | rust/src/server/member_surface.rs:420 | pass | The metric strip carries the member's own models, credentials, requests, and tokens, and the section carries the remaining allowance. |
| The overview reports one day window rather than a sum of windows | rust/src/server/member_surface.rs:490 | pass | The usage store holds one row per model and window, so a sum would count a request twice. |
| The member's tables scroll rather than clip | rust/src/server/member_surface.rs:288 | pass | The table helper wraps every table in the public design system's own scroll region, which is focusable. |
| The console's member usage tables already scrolled | rust/src/server/dashboard/render/admin.rs:754 | pass | The console's shared scroll wrapper was already in place; the plan's earlier claim that they clipped was corrected before the record was written. |
| A credential is shown once and never again | rust/src/server/member_surface.rs:819 | pass | The issue action returns a one-time page in the member document; the account page lists credentials without their secret. |
| The account page states the one-time rule as a standing fact | rust/src/server/dashboard/admin.rs:913 | pass | The note no longer keys on the request token's presence, so it no longer implies a credential was just shown. |
| A member is refused an administrative path in the public voice | rust/src/server/member_surface.rs:358 | pass | The refusal renders in the public design language and carries no administrative datum. |
| The console's administrative refusal uses the same path | rust/src/server/middleware.rs:240 | pass | The middleware's refusal now renders through the member surface rather than a bare console page. |
| The member billing section shares the console's facts | rust/src/server/dashboard/render/billing.rs:256 | pass | One renderer takes a vocabulary, so the two wrappers cannot drift apart in their numbers. |
| The member's usage rows are bounded | rust/src/user_budget.rs:13 | pass | The bound is one published constant, so the row cap is the same wherever it is read. |
| The console styles an in-content anchor | rust/assets/dashboard/static/dashboard.css:55 | pass | The default rule takes the theme's own link token and a focus ring, so an in-content link is never the browser's blue. |
| The console's member navigation is reachable on a phone | rust/src/server/dashboard/render/layout.rs:199 | pass | The console's standalone pages carry the burger that reveals the navigation the stylesheet hides. |
| The guards hold the treatment in place | tests/tooling/test_public_site_member_surface.py:53 | pass | Nine checks cover ownership, the absence of the console stylesheet and of any program, the brand, both navigations, the single gate owner, the phone reachability, the absence of a colour of its own, the console's anchor rule, and the console's navigation. |
| The full verification matrix passes with and without default features | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, the tooling suite, the release-document validator, and the whitespace check all pass. |

## 3. Production implementation evidence

`rust/src/server/member_surface.rs` is new and owns the member surface. It
declares the member's own destinations at
rust/src/server/member_surface.rs:44, decides the gate at
rust/src/server/member_surface.rs:59, builds the member document at
rust/src/server/member_surface.rs:86 and the sign-in document at
rust/src/server/member_surface.rs:108, and renders the shell at
rust/src/server/member_surface.rs:181 and the sign-in shell at
rust/src/server/member_surface.rs:875. Its bodies are written in the public
vocabulary: the sign-in body at rust/src/server/member_surface.rs:320, the
transport refusal at rust/src/server/member_surface.rs:347, the
administrative refusal at rust/src/server/member_surface.rs:358, the
password page at rust/src/server/member_surface.rs:366, the model list at
rust/src/server/member_surface.rs:396, the overview at
rust/src/server/member_surface.rs:420, the account at
rust/src/server/member_surface.rs:515, the upstream grant at
rust/src/server/member_surface.rs:572, the usage at
rust/src/server/member_surface.rs:643, the error at
rust/src/server/member_surface.rs:808, and the one-time credential at
rust/src/server/member_surface.rs:819.

`rust/src/server/public_site.rs` exposes the six internals the shell needs
and nothing more: the site content snapshot at
rust/src/server/public_site.rs:1248, the navigation markup at
rust/src/server/public_site.rs:1368, the public navigation row at
rust/src/server/public_site.rs:1381, the brand sprite at
rust/src/server/public_site.rs:1752, and the footer at
rust/src/server/public_site.rs:4906.

`rust/src/server/auth.rs` chooses the surface. The sign-in page, the
sign-in failure, the transport refusal, and the sign-in unavailability all
render through the public document when the profile is operator-public
(rust/src/server/auth.rs:78), and the response carries the public content
security policy there (rust/src/server/auth.rs:846 and
rust/src/server/auth.rs:864). The member landing page renders the public
overview at rust/src/server/auth.rs:232, the password page renders the public
vocabulary at rust/src/server/auth.rs:394, and the member's refusal of an
administrative path renders in the public voice at
rust/src/server/auth.rs:369.

`rust/src/server/dashboard/admin.rs` follows the same gate. The member
surface decision is at rust/src/server/dashboard/admin.rs:300, and the
member's own pages — the usage page at
rust/src/server/dashboard/admin.rs:717, the account page at
rust/src/server/dashboard/admin.rs:913, and the model list at
rust/src/server/dashboard/admin.rs:1019 — render through the member
document. The credential issue returns the one-time page in the member
document at rust/src/server/dashboard/admin.rs:1777.

`rust/src/server/dashboard/render/billing.rs` is parameterised rather than
duplicated: `render_member_billing` at
rust/src/server/dashboard/render/billing.rs:256 takes a vocabulary, so the
console's section and the member's section read the same facts and differ
only in their words. The panel that gathers those facts is at
rust/src/server/dashboard/billing.rs:457.

`rust/src/public_site.rs` owns the pixel side. The member navigation, the
member's name, and the member's form are at rust/src/public_site.rs:132,
rust/src/public_site.rs:134, and rust/src/public_site.rs:135, and the
member surface's own form rules are at rust/src/public_site.rs:314. No
palette role was added and no colour of the member surface's own was
introduced.

`rust/assets/dashboard/static/dashboard.css` gained the default anchor
rule at rust/assets/dashboard/static/dashboard.css:55, which takes the
theme's own link token. The two asset manifests carry the matching
digests at rust/assets/dashboard/manifest.json:3 and
rust/assets/runtime-manifest.json:47.

`rust/src/server/dashboard/render/layout.rs` gives the console its
navigation back: the standalone page at
rust/src/server/dashboard/render/layout.rs:181 carries the burger at
rust/src/server/dashboard/render/layout.rs:199.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

Executed in this session: formatting, default and no-default strict Clippy,
the no-default-features check, the serial Rust workspace suite, Ruff format
and check, Pyright, the release-document validator, and the whitespace check
all pass. The serial Rust workspace suite reported 1850 passed and 0 failed
across 122 test binaries, with 2 ignored. The tooling suite reported 497
passed and 1 skipped.

Each gate reported once before it passed, and each report was repaired
rather than waived.

Strict Clippy reported one finding in the new code, a needless borrow on the
refusal path: the helper takes the state by reference, so the call passed
`&state` where `state` was wanted. The corrected call is the one at
rust/src/server/auth.rs:374.

The serial suite reported one failure at first, in the console's own
dashboard target, because the console stylesheet's digest is hash-locked in
two asset manifests. The change to the stylesheet changed the file's
digest, so both locks were updated — the stylesheet's own entry at
rust/assets/dashboard/manifest.json:3 and the dashboard-assets entry at
rust/assets/runtime-manifest.json:47 — and the two tests that hold those
locks, the dashboard's own manifest test and the runtime build manifest
test, passed on the next run.

The tooling suite reported two. The new guard file was not formatted, and
it was reformatted rather than excluded. The citation guard was extended to
this record, so it failed while the record did not yet exist; the record was
written and the guard passed.

A review of the change set then found two defects that the gates had not
caught, and both were repaired rather than waived.

The first was a policy defect. The public sign-in page was served under the
console's content security policy, because the sign-in response took the
console path unconditionally. On an operator-public instance the sign-in
page is the public product's front door and it is script-free, so it now
takes the public policy there, and a closed instance keeps the console's.
A unit test holds that split.

The second was a gate defect. The member surface was decided in two places:
the dashboard layer gated on the role, and the auth layer's account page and
member landing page did not gate at all. An administrator could therefore
reach a public-vocabulary member page from the auth layer, and a member
could reach a console-shaped page from the dashboard layer. The decision now
has one owner, rust/src/server/member_surface.rs:59, and both layers call
it.

The plan document itself carried one false claim, which was corrected
before the record was written: it stated that the member's usage tables were
clipped on a narrow viewport. They are not. `render_my_usage` already
wrapped them in the console's shared scroll region, so nothing was owed to
them, and the public surface's own tables scroll for the same reason.

The focused Rust target `public_member_surface` passed with its eight
tests, and the console's own dashboard target passed unchanged.

The pages were also compared on a running instance seeded as an isolated
`public-invited` profile: the public site, the sign-in page, the member
overview, the account page, the model list, and the usage page were
captured at 1280 pixels and at 390 pixels, and the captures were read. Each
member page carries the public brand, both navigation rows, the page head,
the flat sections, and the public footer, and no page loads the console
stylesheet or carries a program. The captures are development evidence and
are not part of the tracked change set.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| The public surface carries no client program | rust/src/server/member_surface.rs:86 |
| The public surface's pixel design system is code-owned | rust/src/public_site.rs:132 |
| Monospace means a label, a metric, or navigation | rust/src/public_site.rs:99 and rust/src/public_site.rs:158 |
| The raised tier stays scarce | rust/src/public_site.rs:248 and tests/tooling/test_public_site_member_surface.py:146 |
| A local instance mounts no public surface | rust/src/server/member_surface.rs:59 |
| A member is refused an administrative path, and the refusal carries no administrative datum | rust/src/server/member_surface.rs:358 |
| The member's own figures stay the member's own | rust/src/server/member_surface.rs:420 |
| No secret, raw body, prompt, or cache key reaches the page | rust/src/server/member_surface.rs:819 |
| Session, request-token, transport, origin, and throttle rules are unchanged | rust/src/server/auth.rs:846 |
| A published figure is the published fact | rust/src/server/dashboard/render/billing.rs:256 |
| Every published figure is also text | rust/src/server/member_surface.rs:288 |
| The console keeps its own content security policy | rust/src/server/auth.rs:846 |

## 6. Failure and recovery review

The milestone adds no store, no cache, no lock, and no background work. The
member surface reads the same facts the member's pages already read, in the
same request, so a failing read fails the page exactly as it did before.

The branding snapshot is the one new read. When it cannot be read, the
member pages render through the fallback shell at
rust/src/server/member_surface.rs:153, which carries the code-owned default
palette, so a member never sees a page in an unresolved theme. The fallback
shell keeps the same navigation and the same actions, so the page remains
usable rather than merely rendered.

Sign-out is a form post that carries the session's request token, so it
needs no client program and no inline handler, and the session's own
invalidation rules apply unchanged. The member's refusal of an
administrative path renders in the public voice and carries no
administrative datum, so a member learns only that the path is not theirs.

There is no partial persistence to reconcile and no idempotency question,
because the milestone writes nothing. A restart changes nothing: the
stylesheet is a code constant and the markup is a pure function of the
figures already published.

## 7. Migration and compatibility review

No schema change, no configuration leaf, no stored state, no protocol
change, and no route change. The markup of the member pages changes on an
operator-public instance, and the console's in-content links change colour.
The routes, the session rules, and every figure are unchanged. A `local`
instance is behaviourally identical.

One plan statement was corrected rather than carried forward: the plan
claimed the member's usage tables were clipped on a narrow viewport, and
they were not. The correction is recorded in section 4 and in the plan
document itself.

The two asset manifests carry new digests for the changed console
stylesheet. The digests are exact, so a build whose stylesheet differs from
the locked one fails rather than shipping an unlocked asset.

## 8. Security review

The member surface adds no data and reads nothing new: the member's own
models, credentials, usage, and allowance were already read by the pages
the member visited.

The content security policy is tightened on the surface it protects. The
member pages and the sign-in page carry no client program, so they are
served under the public content security policy, under which the browser
refuses to run a script even if one were introduced by mistake. A closed
instance keeps the console's own policy, because the console's document
loads the console's stylesheet and script. The console's inline theme
picker is deliberately dropped from the member pages, because a member does
not choose the instance's appearance.

A credential is shown once, at the moment it is created, and never again.
The issue action renders the secret in the member document and returns; the
account page lists the credential's label, creation time, last use, and a
revoke action, and never the secret. The account page's standing note says
so.

No secret, prompt, request body, cache key, or provider-private row is
stored, and the diagnostics stay secret-free. The member's refusal of an
administrative path carries no administrative datum, and the member's pages
carry no other member's usage, credential, or upstream.

## 9. Documentation and operations

`CHANGELOG.md` records the member surface. `AGENTS.md` records that the
signed-in member's own surface is part of the public product, and the gate
that owns the decision. `architecture/overview.md` names
`rust/src/server/member_surface.rs` in the public-deployment row.
`plans/registry.md` and the roadmap carry the registration and the status
row.

The guard `tests/tooling/test_public_site_member_surface.py` reads the
member surface, the public stylesheet, and the console stylesheet, and fails
against a member page that loads the console stylesheet, that carries a
client program, that loses the brand or a navigation, against a second owner
of the gate, against a member navigation that cannot be reached on a phone,
against a colour of the member surface's own, and against a console
stylesheet that leaves an in-content anchor unstyled. The citation guard now
covers this record as well, so its evidence is held to the same rules as the
records it follows.

No operator action is required: the member surface needs no configuration,
and the change is visible on the next request.

## 10. Unresolved findings

Nothing remains outstanding for M054.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The member surface drops the console's theme picker, so a member cannot change the instance's appearance. | A member cannot restyle the instance. | None. The operator chooses the instance's appearance, the member reads it, and the picker's inline handler would need a client program that the public surface may not carry. |
| low | The member's overview reports the latest UTC day window, while the public statistics page reports a trailing 24-hour request window. | The two figures a reader compares are not the same measure. | None. The overview says which window it reports, and the usage store holds one row per window, so a rolling sum would count a request twice. |
| low | A credential is shown once, so a member who loses it must issue a new one rather than recover it. | A member who misplaces a secret reissues it. | None. The secret is never stored in a recoverable form, and the account page states the rule. |
| low | The console's default anchor rule takes the theme's own link token, so the guard holds that a rule exists rather than that every bundled theme's link token clears 4.5:1. | A theme with a low-contrast link token still yields a low-contrast link. | None. The rule is the console's own link token, so a console link and an in-content link are the same colour, and the theme is the operator's own declaration rather than a published surface. |
| low | The sign-in page offers the intake paths the instance actually serves, so an instance with neither self-service registration nor invitations offers neither. | A visitor on such an instance finds no route to create an account. | None. A link to a page the instance does not serve is worse than no link, and the operator's own decision closed those paths. |

## 11. Roadmap disposition

Milestone 054 closes. The signed-in member's own surface is part of the
public product, and the change touched presentation, the sign-in surface,
and the console's own defects. Roadmap row 54 reads `closed`, and the
implementation plan's status is `implemented`. The operator console's own
pages and the public site's own pages are unchanged, and no closed
milestone's scope was reopened.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; its row in the
  recently closed table; the public deployment subsystem row's closed
  range, which now reads M011–M054; the most-recently-closed summary line,
  which now names this milestone; and a dated registration paragraph.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 54's row in
  the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/054-the-member-surface-is-the-public-product.md`:
  the plan, whose status is `implemented`.
