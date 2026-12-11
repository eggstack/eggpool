# Public Deployment Milestone 054 — The member surface is the public product

Status: implemented

Repository baseline: `526bc67d`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-54--the-member-surface-is-the-public-product`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0019-the-public-information-surface.md` (accepted; the public
  surface is a distinct surface with its own gates, and the console is not
  part of it)
- `plans/adrs/ADR-0022-public-surface-default-palette-and-type-system.md`
  (accepted; the type system is split by role)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (accepted; the public surface owns its pixel design system)
- `plans/adrs/ADR-0028-interactive-public-statistics-without-script.md`
  (accepted; the public surface carries no client program)
- None other is required: the milestone adds no route, no query, no figure,
  and no disclosure dimension.

Primary class: polish

## 1. Objective

Make the signed-in member's own surface part of the public product, rather
than a doorway into the operator console.

An operator-public instance has two surfaces today. The public site is
server-rendered from the public design system, carries the operator's brand,
and answers every anonymous visitor. The console is the operator's tool: a
monospace, dense, operator-styled application. A member of that instance is
neither. The member signs in at `/login` and lands in the console: a bare
panel with no brand, and then a console top bar that still says "EggPool"
even when the operator has named the instance something else.

The member's own pages are reachable, and their features work, but the
member is served the operator's application. This milestone makes the
member's surface part of the public product: the public brand, the public
palette, the public navigation, and a route back to the public site.

## 2. Why this milestone is ready

No decision is outstanding. ADR-0019 separates the public surface from the
console, ADR-0022 and ADR-0026 give the public surface its own type system
and pixel design system, and ADR-0028 keeps the public surface free of a
client program. The member pages, the session layer, and the registration
surface are all closed scope: M005, M006, and M017 are closed, and the
member routes were established with the on-prem user access work.

The milestone is a presentation pass over closed scope. It adds no route, no
query parameter, no figure, no stored state, and no migration.

## 3. Current implementation evidence

- The registration surface already renders through the public document shell
  with the public stylesheet and the public palette
  (`rust/src/server/registration.rs`, `public_document`; `rust/src/server/public_site.rs`,
  `registration_document`).
- The sign-in surface does not: `/login` renders `session_document`, which
  links `/static/dashboard.css` and `/static/theme.css` and carries no
  brand, no link back to the site, and no link to registration or recovery
  (`rust/src/server/auth.rs`).
- The member pages render through `member_standalone_page`, which links the
  same two console stylesheets and a console top bar whose wordmark is the
  literal "EggPool" (`rust/src/server/dashboard/render/layout.rs`,
  `standalone_page`).
- The member navigation is the console's: `MY ACCOUNT`, `MY MODELS`,
  `USAGE`, `PASSWORD`, and a console theme picker
  (`rust/src/server/dashboard/render/layout.rs`, `MEMBER_NAVIGATION`).
- The member's landing page is a separate, sparse surface: three cards and
  no navigation, reached by the sign-in redirect
  (`rust/src/server/auth.rs`, `member_landing_html`; `MEMBER_LANDING_PATH`).
- The member console has no burger and no script, while the console
  stylesheet hides `.topnav-menu` below 761px
  (`rust/assets/dashboard/static/dashboard.css`, the `max-width: 760px`
  block). The member's navigation is therefore unreachable on a phone.
- The member usage tables already scroll: `render_my_usage` wraps them
  in the console's own `.table-scroll` region
  (`rust/src/server/dashboard/render/admin.rs`, `scroll_table`). The
  tables are not clipped, so nothing is owed to them; the public surface's
  own tables scroll for the same reason.
- The console stylesheet has no default rule for an anchor. `table.data td a`
  and `.show-disabled-toggle` are styled; every other in-content link falls
  back to the browser's blue, which is about 2.1:1 against the dark bundled
  themes and below the 4.5:1 text floor.
- The credential note on the account page is keyed on the presence of the
  session's CSRF cookie, so it is rendered on every page load rather than
  after a credential is created (`rust/src/server/dashboard/admin.rs`,
  `my_account_page`).

## 4. Invariants that must not regress

- The public surface carries no client program: the member surface is
  server-rendered and script-free, so it may be served under the public
  content security policy.
- The public surface's pixel design system is code-owned: the member surface
  uses the same stylesheet and the same projected palette roles, and adds no
  colour of its own.
- Monospace means a label, a metric, or navigation: a headline is not a
  label, so the member page heads keep the UI sans stack.
- The raised tier stays scarce: a member card is not a raised element.
- A `local` instance mounts no public surface, so its member pages keep the
  console shell unchanged.
- A member is refused an administrative path and the refusal carries no
  administrative datum.
- The member's own figures stay the member's own: no other member's usage,
  credential, or upstream appears on a member page.
- No secret, raw body, prompt, or cache key reaches the page, the log, or a
  diagnostic. A newly issued credential is shown once and never again.
- Session, CSRF, transport, origin, and throttle rules are unchanged.

## 5. Scope

### In scope

- The sign-in page, the sign-in failure, the transport refusal, the member
  landing page, the password page, and the member refusal: rendered in the
  public design language with the operator's brand, under the public
  content security policy, when the instance is operator-public.
- The member's own pages: the overview, the account, the models, and the
  usage, rendered in the public design language with the public navigation,
  a member navigation, a route back to the public site, and a sign-out
  action.
- The member landing page becomes the member's overview: the member's own
  models, credentials, usage, and remaining allowance.
- The console's default anchor colour, so an in-content link is never the
  browser's blue.
- The member usage tables keep their scroll wrapper on a narrow viewport.
- The credential note states the one-time rule instead of pretending to be a
  flash.
- The guards that hold the treatment in place.

### Explicitly out of scope

- The operator console's own pages: an administrator's dashboard, tables,
  and editors are unchanged.
- The public site's own pages: the landing page, the directory, the model
  pages, the comparison, the statistics page, the pricing page, and the
  documentation section are unchanged.
- A new route, a query parameter, a figure, a stored value, a migration, or
  a configuration leaf.
- A client program, a third-party asset, or a web font.
- The console theme picker on a member page: the operator chooses the
  instance's appearance, and a member does not.
- Invitation, billing, and settlement behaviour, which are unchanged.

## 6. Required production changes

- `rust/src/server/public_site.rs`: a member document builder that renders
  the public stylesheet, the public palette, the public brand, the public
  navigation, the member navigation, a sign-out action, and the public
  footer; a sign-in document builder; and a fallback shell for each, so a
  page never renders without a palette.
- `rust/src/server/auth.rs`: the sign-in, the sign-in failure, the
  transport refusal, the member landing, the password page, and the member
  refusal choose the public document when the profile is operator-public and
  keep the console document otherwise.
- `rust/src/server/dashboard/admin.rs`: the member's pages render through
  the member document when the profile is operator-public.
- `rust/src/server/dashboard/render/admin.rs`: the member's pages are
  rendered in the public vocabulary; the overview carries the member's own
  summary; the usage tables scroll.
- `rust/src/public_site.rs`: the stylesheet gains the member navigation and
  the member account sections. No palette role is added.
- `rust/assets/dashboard/static/dashboard.css`: a default anchor rule
  using the theme's own link token.
- `rust/tests/`: the focused evidence for the member surface.
- `tests/tooling/`: the guard for the member surface and for the console's
  link colour.

## 7. Ordered work packages

### Work package A — The member document

Intent: give the member surface the public product's own shell.

Required changes: the shell carries the public stylesheet and the projected
palette, the operator's brand and logo, the public navigation, a member
navigation, a sign-out action that posts the session's CSRF token, and the
public footer. It is server-rendered and script-free, so it is served under
the public content security policy.

Acceptance evidence: the served member page carries the public palette and
the brand, names the member's destinations, offers a route back to the
public site, and no member page loads the console stylesheet.

### Work package B — The sign-in surface

Intent: make the sign-in page part of the product the visitor came from.

Required changes: the sign-in page carries the brand and the public
navigation; it links to registration when the instance offers it and to
password recovery when a mailer is configured; it keeps the transport
refusal, the same-origin refusal, and the throttle refusal.

Acceptance evidence: the served sign-in page names the brand, links back to
the site, and offers the intake paths the instance has; the refusals keep
their status codes and their messages.

### Work package C — The member's own pages

Intent: render the member's pages in the public design language.

Required changes: the account, the models, and the usage pages carry the
public vocabulary: the page head, the flat sections, the cards, the
scrollable tables, and the metric strip. The overview page states the
member's own models, credentials, usage, and remaining allowance. The
member's navigation is a scrolling row, so a phone reaches every
destination rather than losing them below the fold.

Acceptance evidence: the served pages carry the public vocabulary, the
member navigation is reachable on a phone, and the usage tables scroll
rather than clip.

### Work package D — The console's own defects

Intent: fix the two console defects the review found.

Required changes: the console stylesheet gains a default anchor rule that
uses the theme's link token; the console's own member pages gain the
navigation burger that reveals their navigation, because the stylesheet
hides it below 761 pixels; the credential note states the one-time rule as
a standing statement.

Acceptance evidence: an in-content link is the theme's link colour and not
the browser's blue; the console's member navigation is reachable at a phone
width; the usage tables scroll at a phone width.

### Work package E — The guards

Intent: hold the treatment in place.

Required changes: a tooling guard checks that a member page carries the
public palette, the brand, and the member navigation, and that it does not
load the console stylesheet; the design-language guard is extended for the
member's new selectors; a guard checks that the console styles an
in-content anchor.

Acceptance evidence: the tooling suite passes.

## 8. Failure, cancellation, restart, contention semantics

The milestone adds no store, no cache, no lock, and no background work. The
member surface reads the same facts the member's pages already read. A
failing read fails the page exactly as it did before. When the public
branding snapshot cannot be read, the member pages fall back to the public
fallback shell, which carries the code-owned default palette, so a member
never sees a page in an unresolved theme.

## 9. Compatibility and migration

No schema change, no configuration change, and no protocol change. The
markup of the member pages changes on an operator-public instance, and the
console's in-content links change colour. The routes, the session rules, and
every figure are unchanged. A `local` instance is behaviourally identical.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui --test public_site -- --test-threads=1`
- `uv run pytest tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_site_design_language.py -q`
- The full serial workspace suite and the full tooling suite.

## 11. Required verification commands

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

Plus the narrowest focused target(s) for the change. Do not claim commands
not actually run in the closure record.

## 12. Documentation updates

- `AGENTS.md`: the member surface's public design language and its gate.
- `CHANGELOG.md`: the milestone's entry.
- `architecture/overview.md`: the public-deployment row.
- `plans/subsystems/public-deployment-roadmap.md`: the milestone and its
  status row.
- `plans/registry.md`: the implementation, the closure, and the subsystem
  range.

## 13. Acceptance criteria

- The sign-in page carries the operator's brand, links back to the public
  site, and offers registration and password recovery when the instance has
  them.
- The member's pages carry the public stylesheet, the public palette, the
  operator's brand, the public navigation, a member navigation, and a route
  back to the public site.
- The member's navigation is reachable at a phone width.
- The member's usage tables scroll rather than clip.
- The member's overview states the member's own models, credentials, usage,
  and remaining allowance.
- No member page loads the console stylesheet, and no member page carries a
  client program.
- A `local` instance keeps the console member surface unchanged.
- An in-content console link is the theme's link colour and not the
  browser's blue.
- Every member feature still works: registration, sign-in, the password
  change, the credential issue and revoke, the personal upstream grant and
  refusal, the model list, the usage figures, and the budget API.

## 14. Stop conditions

Stop and report rather than improvise when: an unresolved architecture
decision changes ownership; a hard dependency is absent; a migration would
be unsafe; repository evidence contradicts a canonical invariant; external
evidence is unavailable; or the scope expands into another subsystem.

## 15. Closure evidence required

The exact command list and its results, the served markup of the sign-in
page and of each member page, the live captures at a desktop width and at a
phone width, the guard's new checks, and the finding list with its
severities.

## 16. Handoff notes

The Rust suite is serial: `--test-threads=1`. Never run the tooling suite
beside a cargo build. The live instance for the captures is an isolated
`public-invited` profile seeded under `artifacts/m054-verify` and serves on
port 11893; its environment must be exported in the same shell that starts
it. The untracked `artifacts/**` tree and `mock.pid` are never staged.
