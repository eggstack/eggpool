# Public Deployment Milestone 056 — The member's support and service-state surfaces

Status: implemented

Repository baseline: `c7a80697` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-56--the-members-support-and-service-state-surfaces`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` (accepted; the public
  surface is a distinct surface with its own gates)
- `plans/adrs/ADR-0027-operators-may-publish-markdown-pages.md` (accepted; the
  operator's own pages live in a separate, bounded namespace)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (accepted; the member surface carries no client program)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (accepted; the public surface owns its pixel design system)
- None other is required: the milestone adds no public route, no published
  figure, and no disclosure dimension. If the implementation finds it must
  name a provider, publish a traffic figure, or open the surface to an
  anonymous visitor, it has grown past this milestone and must stop.

Primary class: capability

## 1. Objective

Give a member of an operator-public instance two things it does not have
today: a way to reach the operator, and a way to see whether the instance is
serving.

Neither exists. The public site has no contact or status page, the footer
names no one to contact, and no configuration carries a support address. A
member whose client fails has no channel to the operator and no way to tell
whether the instance is at fault.

This milestone adds one operator-stored contact destination and one member
page that renders it beside the instance's own service state and the intake
paths the instance actually serves. It does not build a ticketing system, a
status page with incident history, or a public availability board.

## 2. Why this milestone is ready

No decision is outstanding. ADR-0019 keeps the member surface distinct,
ADR-0026 gives it a design system, and ADR-0027 already provides the
operator's own Markdown page namespace, which is how a visitor-facing support
page is published today. M005, M015, M017 and M054 are closed, so the
operator-stored site content, the console editor, the documentation, and the
member surface exist. The instance's own service state already exists as a
secret-free aggregation behind the readiness check and performs no outbound
probe.

The milestone adds one stored value on an existing table, one member route,
and one navigation entry. It publishes no traffic figure, names no provider
and no upstream account, and discloses nothing about any member.

## 3. Current implementation evidence

- The stored public site vocabulary is eight slugs — home, stats, pricing,
  about, faq, terms, privacy, quickstart — and none of them is a contact or
  a status page (`rust/src/public_site_content.rs`, `PAGE_SLUGS`).
- The footer renders three columns — Product, Service, Legal — and names no
  contact destination (`rust/src/server/public_site.rs`,
  `render_footer`).
- No configuration leaf, migration column, or stored value carries a support
  address. The operator's stored site content is the singleton
  `public_site_state`, whose text columns are currency label, brand name,
  tagline, intro, pricing copy, terms URL, and privacy URL
  (`rust/assets/db/migrations/0079_public_site_content.sql`), with the
  appearance overrides added additively in v80.
- That singleton is already editable from the console: its editor renders
  one form posting to `/admin/site/state`
  (`rust/src/server/dashboard/render/site.rs`, `PublicSiteStateForm`,
  `set_public_site_state`), and the form's fields are the stored columns.
  Adding a column and its field is the established pattern, not a new one.
- The migration head is `0085_public_model_offering.sql`, so the next free
  version is `0086`, and `rust/assets/db/migrations/checksums.json` is the
  manifest every migration's entry goes into.
- The operator may already publish a visitor-facing support page through the
  bounded Markdown namespace `/site/pages/{slug}`, and such a page appears
  in the footer and in the public navigation when the operator marks it for
  navigation (`rust/src/server/public_site.rs`, `operator_nav_pages`).
  What is missing is a structured contact the code can rely on, and a
  member-facing surface.
- The member navigation offers five destinations and none of them is a
  support or status destination (`rust/src/server/member_surface.rs`,
  `MEMBER_DESTINATIONS`, `render_member_navigation`).
- The instance's own service state is aggregated in
  `rust/src/operations/status.rs` — a proxy status snapshot, per-provider
  health summaries, a runtime health summary, and an offline snapshot — and
  is the same aggregation the readiness check uses. It performs no outbound
  probe and emits no secret. The snapshot's own proxy block carries
  `status`, `ready`, `available`, `version`, `base_url`,
  `uptime_seconds`, `model_count`, `routable_accounts`,
  `enabled_accounts`, and `reason_code` (`ProxyHealthSummary`), so the
  page must state which of those it reads rather than take the struct.
- The intake paths an instance serves are already computed for the sign-in
  page: registration, recovery, and invitation availability
  (`rust/src/server/member_surface.rs`, `signin_actions`).
- The member surface's pages are server-rendered and script-free, so they may
  be served under the public content security policy.

## 4. Invariants that must not regress

- The stored public site content remains one table with one singleton. No
  second state table is added.
- The stored value is operator-authored content, bounded in length, and
  validated in the Rust layer rather than by a SQL shape alone.
- Every console write stays CSRF-checked, administrator-fenced, audited, and
  redirecting.
- The member page names no provider, no upstream account, no model owner,
  and no request, and it publishes no account or model count. It reads an
  allowlisted subset of the aggregation — `status`, `ready`, `available`,
  `reason_code`, and the observation time — and nothing else, because the
  struct it reads also carries `model_count`, `routable_accounts`, and
  `enabled_accounts`.
- The instance's service state is read from the existing aggregation. This
  milestone adds no outbound probe, no poller, and no background task.
- The public site's route vocabulary, page vocabulary, figures, and
  disclosure boundary are unchanged. No public path is added.
- The member surface stays server-rendered and script-free.
- The public surface's pixel design system stays code-owned. No colour, font,
  or raised element is added.
- No secret reaches the page, the log, or a diagnostic.
- Session, CSRF, transport, origin, and throttle rules are unchanged.

## 5. Scope

### In scope

- One operator-stored contact destination on `public_site_state`: a
  nullable, bounded text column holding an email address or an absolute
  http(s) address, validated in the Rust layer.
- One field in the existing console public-site editor that writes it, with
  the editor's existing CSRF, administrator, audit, and redirect rules.
- One member route that renders the contact destination, the intake paths the
  instance serves, and the instance's own service state.
- One member navigation destination for that route.
- A tooling guard that keeps the member page free of a provider identifier,
  an upstream account name, and an upstream secret.

### Explicitly out of scope

- Incident history and a public status board. The instance keeps no incident
  record, and inventing one is a separate decision with its own storage.
- Per-model availability, provider identity, upstream account identity, and
  any traffic figure. Those stay under the disclosure decisions already in
  force.
- An anonymous-visitor status page. A visitor-facing support page is
  published today through the operator's Markdown namespace; this milestone
  does not add a public route or a published figure.
- An outbound probe, a poller, a background task, or a stored snapshot of
  the instance's condition.
- A ticketing system, a chat widget, a status subscription, or any
  third-party service.
- An email to the operator, an email to the member, or any notification.
- Per-member support history and an administrator view of a member's page.

## 6. Required production changes

**Storage.** One additive migration adds one nullable, bounded text column
to `public_site_state`. The migration is the next free version —
`0086_*`, because `0085_public_model_offering.sql` is the head and v1–v85
are immutable — and it takes an entry in
`rust/assets/db/migrations/checksums.json`, the manifest the runtime
manifest already lists. The column is absent by default, so an upgraded
instance behaves exactly as it behaved before. Its bound is one number
stated once and repeated in the Rust layer, 2048 bytes, matching
`terms_url` and `privacy_url` beside it, because a tooling guard compares
the Rust bound to the SQL bound.

**The stored value.** The column holds the operator's contact destination:
either an email address or an absolute http(s) address. The shape is
decided in the Rust layer, because a SQL predicate cannot decide what an
address is. An absent value means the instance has no declared contact, and
the member page says so rather than inventing one.

**The console write.** The existing public-site editor gains one field. The
write path is the editor's existing one: a console request, CSRF-checked,
administrator-fenced, audited, and redirecting. An empty submission clears
the value rather than storing an empty string.

**The service state.** The page reads the instance's own condition from the
existing aggregation in `rust/src/operations/status.rs`, through an
allowlisted projection rather than the whole snapshot: `status`, `ready`,
`available`, `reason_code`, and the observation time, and no account,
model, version, or address figure. The page states whether the instance is
serving requests, whether it is ready, and, when it is not, a bounded reason
drawn from the aggregation's own vocabulary. It
adds no probe, no poll, and no stored snapshot, so the page is true at the
moment it is rendered and says so.

**The member page.** The page renders in the member surface's shell, under
the member navigation. It carries the contact destination, the intake paths
the instance serves, and the service state. It adds no form unless the
contact needs one, and any form it does add carries the session's CSRF
token.

**Authorization.** The route is behind the session gate and the existing
transport refusal. An administrator keeps the console. A closed instance
keeps its console member surface unchanged and mounts no support route.

## 7. Ordered work packages

### Work package A — The stored contact destination

Intent: give the instance one operator-declared way for a member to reach
the operator.

Required changes: add the migration and its checksums entry; add the
column to the stored site content read and write paths; validate the shape
in the Rust layer; reject a value that is neither an email address nor an
absolute http(s) address with the editor's own error wording.

Acceptance evidence: an instance upgraded from the baseline behaves
unchanged; a valid address is stored and read back; an invalid address is
refused and nothing is stored; an empty submission clears the value; the SQL
bound and the Rust bound are the same number and a tooling guard proves it.

### Work package B — The console editor field

Intent: the operator sets the contact the same way they set every other
piece of the site's content.

Required changes: add one field to the public-site editor; route its write
through the editor's existing CSRF, administrator, audit, and redirect
path; render the stored value back into the field.

Acceptance evidence: the field round-trips; the write is audited with the
editor's other writes; a non-administrator is refused; a request without
the session's CSRF token is refused.

### Work package C — The member's support page

Intent: a member reaches the operator and sees the instance's condition.

Required changes: add the member route; render the contact, the intake
paths, and the service state; add the member navigation destination; keep
the page free of a provider, an account, a model owner, and a request.

Acceptance evidence: the page renders for a member; the page states the
contact the operator declared and no other; the page states the instance's
condition from the aggregation and names a provider nowhere; the page
renders no account count and no model count; an administrator keeps the
console; a closed instance keeps its console member surface.

### Work package D — The guard and the documentation

Intent: keep the page's disclosure boundary written down.

Required changes: add a tooling guard that fails when the member support
page or its renderer carries a provider identifier, an upstream account
name, an upstream secret, `model_count`, `routable_accounts`, or
`enabled_accounts`; document the new stored column and the new
member destination in the operator-facing documentation.

Acceptance evidence: the guard fails against a renderer that names a
provider; the guard passes on the shipped page; the documentation names the
new column and the new destination.

### Work package E — Live capture and the verification matrix

Intent: prove the page is true.

Required changes: none beyond the capture.

Acceptance evidence: on an isolated operator-public instance, an operator
sets a contact, a member reaches the page and sees that contact; the page
shows the instance as serving; the captured page is read at a desktop width
and at a phone width; the captured markup is searched for a provider
identifier and an account name and neither appears.

## 8. Failure, cancellation, restart, contention semantics

The page reads two things that may fail independently: the stored contact
and the service state. A read failure in either is rendered as a refusal
for that part of the page, never as an empty value that reads as "the
operator declared no contact" or "the instance is healthy".

The service state is read at render time. It is a snapshot, not a
subscription, and the page says when it was read, so a member is never told
a stale condition is a current one. No state is written by the page, so a
cancelled request leaves nothing behind and a restart changes nothing.

A concurrent operator write to the stored contact is an atomic replace, so
the page reads either the old value or the new one and never a mixture. The
service-state aggregation is read without a lock it does not need; it is
the same aggregation the readiness check already uses concurrently.

## 9. Compatibility and migration

One additive migration adds one nullable column to an existing table. An
instance that never sets it renders the page as having no declared contact
and behaves exactly as it behaved before the upgrade. No column is dropped,
no row is rewritten, no other table changes, and no configuration leaf is
added, so the public site's reload rows are unchanged.

The console editor gains one field, which is a console surface change and
not a configuration change. The public site's stored page vocabulary, its
route vocabulary, its figures, and its disclosure boundary are unchanged.

## 10. Required tests

- Unit tests for the stored value: an absent value, a valid email address, a
  valid http(s) address, an invalid address, an over-long address, and a
  whitespace-bearing address.
- Unit test for the service-state projection: it reads only the allowlisted
  fields, and a rendered page carries no account count and no model count.
- Integration tests in `rust/tests/public_member_surface.rs`: a member
  reaches the page; the page carries the operator's declared contact; the
  page names no provider and no upstream account; the page renders no
  account count and no model count; the page renders a refusal rather than a
  false condition when the service state cannot be read; an administrator
  keeps the console; a closed instance keeps its console member surface.
- Console tests for the editor write: the field round-trips, a
  non-administrator is refused, a missing CSRF token is refused, and the
  write is audited.
- Migration test: an instance at the baseline schema upgrades and renders
  every page it rendered before.
- Tooling test: the member support page's source carries no provider
  identifier, no upstream account name, and none of `model_count`,
  `routable_accounts`, or `enabled_accounts`; and the Rust column bound
  equals the SQL bound.
- Rust tests run serially with `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

Plus the focused targets:

```bash
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

The closure record must state which of these commands were actually run.

## 12. Documentation updates

- The operator-facing deployment and configuration documentation: the new
  stored column and the console field that writes it.
- `rust/src/public_site_docs.rs`: the documentation topic that tells a
  member how to reach the operator, if the current text does not already.
- `plans/subsystems/public-deployment-roadmap.md`: this milestone's status
  row when it closes.
- `plans/registry.md`: this milestone's status.
- `CHANGELOG.md`: an entry naming the member support page.
- `AGENTS.md`: a convention line stating that the member support page
  names no provider, no upstream account, and no account or model count, and
  that the stored contact lives on `public_site_state` rather than in a
  second table or a configuration leaf.

## 13. Acceptance criteria

- An operator can declare one contact destination from the console and read
  it back.
- A member of an operator-public instance reaches a page that states that
  contact, the intake paths the instance serves, and whether the instance is
  serving requests.
- The page names no provider, no upstream account, no model owner, and no
  request.
- The page reads the instance's condition from the existing aggregation and
  performs no outbound probe.
- A read failure renders as a refusal and never as a healthy or empty
  value.
- The member navigation carries the new destination.
- The public site's routes, pages, figures, and vocabulary are unchanged.
- An administrator and a closed instance keep their existing surfaces.

## 14. Stop conditions

Stop and report rather than improvise when: the milestone would need a
public route, a published figure, an incident store, or a provider
identity; the service state cannot be read without an outbound probe; the
stored contact would need a second table or a configuration leaf; the
console write would need a new audit actor; the member page would need a
client program; or the scope grows into a ticket system, a status
subscription, or a notification.

## 15. Closure evidence required

The closure record must contain, with every code citation written as a
`path:line` that resolves inside the repository: the exact baseline and the
exact implementation commit; the migration and its checksums entry; the console
editor's field before and after a write, with the audit row shown; the
member page captured live from an isolated operator-public instance, read
before the record is written; the captured markup searched for a provider
identifier, an upstream account name, and a secret, with none present; the
upgrade path from the baseline schema shown to render every page it
rendered before; the list of verification commands that were actually run
with their results; the tooling guard's failure against a forbidden
identifier; and an explicit statement of what was not verified.

## 16. Handoff notes

The parent session does the work. Subagents are unreliable on this codebase.

Rust tests are serial. Never run the tooling suite beside a cargo build.

The stored site content is the `public_site_state` singleton. Adding one
column to it is the established way to add operator-authored content; do
not add a second table and do not add a configuration leaf, because the
public site deliberately has no configuration leaf for its content.

Every console write in this repository is CSRF-checked, administrator-fenced,
audited, and redirecting. The new field uses that existing path rather than
a new one, and it must not mint a new audit actor.

The member surface is served under the public content security policy and
carries no client program. A page that needs an interactive widget is
out of scope by construction.

The aggregation's struct is wider than this page. Read the allowlisted
projection, not `ProxyStatusSnapshot` as a whole: `model_count`,
`routable_accounts`, and `enabled_accounts` are operator facts, and taking
the struct is the easiest disclosure mistake this milestone can make.
