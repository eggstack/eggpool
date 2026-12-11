# Public Deployment Milestone 056 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/056-the-members-support-and-service-state-surfaces.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-56--the-members-support-and-service-state-surfaces`

Repository baseline reviewed: `23e5638f` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `2e9a1a6f` — the implementation commit for M056: it carried the additive
  migration and its checksums entry, the stored column and its validation,
  the console editor field, the member route and its allowlisted
  service-state projection, the tooling guard, and the documentation. The
  change set was created from `23e5638f` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked capture
  tree and `mock.pid` are development artefacts and are not part of the
  change set.

## 1. Executive finding

Milestone 056 is closed. A member of an operator-public instance had no way
to reach the operator and no way to tell whether the instance was at fault.
The public site named no one; the footer carried no contact; no configuration
leaf carried a support address. The console could not record one either,
because there was nowhere to record it. A member whose client failed at
three in the morning had no channel and no way to distinguish a broken
client from a broken instance.

Both halves now exist. The operator declares one contact destination — an
email address or an absolute http(s) URL — from the console editor at
`/admin/site`, and it is stored on the existing `public_site_state`
singleton, which already carried the operator's branding, tagline, theme,
and colours. It is one additive nullable column, bound to 2048 bytes on
both sides of the write, and its shape is validated in the Rust layer
rather than by the SQL constraint alone. An upgraded instance that declared
nothing renders exactly what it rendered before, because the column is
absent by default.

The member's support page states three things and nothing else: the contact
the operator declared, the intake paths this instance actually serves, and
the instance's own condition. The condition is read from the existing
secret-free aggregation the readiness check already computes, and it is
read as an allowlisted projection — status, ready, available, reason code,
and the observation time. The struct it reads also carries `model_count`,
`routable_accounts`, `enabled_accounts`, a version, and an address; none of
those reaches the page, because the page never takes the struct whole. A
read that fails renders as a refusal that says the stored contact could not
be read, and never as a healthy or an empty value.

The route is mounted only under an operator-public profile, so a closed
instance mounts no support route at all, and an administrator keeps the
console's own view of the same three facts. The page adds no public route,
no published figure, no incident store, no outbound probe, and no
notification, and the public site's route vocabulary, page vocabulary,
figures, and disclosure boundary are unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| An operator can declare one contact destination from the console and read it back | rust/src/server/dashboard/render/site.rs:328 | pass | The editor field is rendered with the stored value, and the console saved `support@acme-gateway.test` on a live instance. |
| The stored value is bounded and validated in the Rust layer | rust/src/public_site_content.rs:730 | pass | The write path checks the bound and the shape; a value outside either is refused with a named error. |
| The stored value lives on the existing singleton | rust/assets/db/migrations/0086_public_site_support_contact.sql:6 | pass | One additive nullable column on `public_site_state`; no second state table. |
| A member reaches a page that states the contact | rust/src/server/member_surface.rs:1615 | pass | The live member page rendered `support@acme-gateway.test` as a mailto link. |
| The page states the intake paths the instance serves | rust/src/server/member_surface.rs:1632 | pass | Registration and recovery appear when self-service registration is on, and the invitation path appears when invitations are on; an instance that serves neither shows none. |
| The page states whether the instance is serving | rust/src/server/member_surface.rs:1641 | pass | The live page rendered status `ready`, ready `yes`, serving `yes`, and the observation time. |
| The page names no provider, no upstream account, no model owner, and no request | rust/src/server/member_surface.rs:1490 | pass | The service state is an allowlisted projection; the captured markup carries no provider, account, model count, or account count. |
| The page reads the condition from the existing aggregation and probes nothing | rust/src/server/member_surface.rs:1510 | pass | The read is `build_status_snapshot`, the aggregation the readiness check already computes; no outbound probe was added. |
| A read failure renders as a refusal | rust/src/server/member_surface.rs:1476 | pass | The three contact states are distinct: declared, absent, and unreadable, and the unreadable one says so. |
| The member navigation carries the new destination | rust/src/server/member_surface.rs:52 | pass | The member navigation carries eight destinations, the new one among them, and the captured page shows it. |
| The public site's routes, pages, figures, and vocabulary are unchanged | rust/src/server/mod.rs:1629 | pass | The support route is mounted inside the operator-public block, so no public path was added and no published figure moved. |
| An administrator and a closed instance keep their existing surfaces | rust/src/server/member_surface.rs:70 | pass | The gate is the profile and the role together; an administrator gets the console's own view of the same facts, and the handler branches on that gate at rust/src/server/member_surface.rs:1641. |

## 3. Production implementation evidence

- Storage: `rust/assets/db/migrations/0086_public_site_support_contact.sql`
  adds one nullable `support_contact` column to `public_site_state`, with a
  2048-byte length constraint, and the migration census and the checksums
  manifest move from 85 to 86. The manifest carries the new file's digest
  at `rust/assets/db/migrations/checksums.json:88`:
  `"0086_public_site_support_contact.sql": "72fd67e48c389efc51464c81c6be1168c53ddd4ebe0fa4ac9548b2c7637dbc95"`.
- Validation: `rust/src/public_site_content.rs:56` states the bound as
  `MAX_SUPPORT_CONTACT_BYTES`, and `rust/src/public_site_content.rs:1378`
  accepts an email address or an absolute http(s) URL and refuses anything
  else. The bound is one number on both sides of the write.
- Read and write: `rust/src/public_site_content.rs:157` carries the value on
  the state, `rust/src/public_site_content.rs:289` carries it on the update,
  and `rust/src/public_site_content.rs:726` validates it before the write.
- Operator surface: `rust/src/server/dashboard/site.rs:23` carries the form
  field and `rust/src/server/dashboard/site.rs:238` merges the submitted
  value with the stored one; `rust/src/server/dashboard/render/site.rs:328`
  renders the input.
- Member surface: `rust/src/server/member_surface.rs:1476` declares the
  contact's three states, `rust/src/server/member_surface.rs:1490` declares
  the allowlisted service state, `rust/src/server/member_surface.rs:1510`
  builds that projection from the existing aggregation, and
  `rust/src/server/member_surface.rs:1615` renders the page.
- Routing: `rust/src/server/mod.rs:1629` mounts the support route inside the
  operator-public block, so a closed instance mounts no support route.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

### Results

Formatting clean; strict Clippy clean on the default and the no-default
feature sets; the no-default check clean; the serial Rust suite passed 1876
tests with 0 failed and 2 ignored across 122 suites; the tooling suite
passed 513 tests with 1 skipped; the release-docs validation reported
`status: pass` over 7 documents. No command timed out and none was skipped.

Runtime evidence, from an isolated operator-public instance: the console
editor at `/admin/site` saved a contact, the value persisted in
`public_site_state.support_contact`, and the member's support page
rendered that contact, the intake paths, and the service state — status
`ready`, ready `yes`, serving `yes`, observed at `2026-12-11T11:51:27Z` —
and the captured page source carried no provider identifier, no upstream
account name, and no account or model count. The page was captured at
1440×900 and at 390×844; neither capture reported body overflow, duplicate
element ids, or console errors.

The forbidden-identifier search on the captured support page was explicit:
the provider id `acme-upstream`, the upstream account name `primary`, the
model id `acme-large`, the provider's environment-variable name, a `sk-`
prefix, an `epk1_` credential, and a bearer value. The provider id, the
model id, and every secret pattern were absent. The account name appeared
only inside the page's inlined stylesheet, ten times, as the palette token
`--site-primary`; it appeared zero times outside that stylesheet, so the
upstream account name never reached the page.

### The console editor, before and after a write

The editor's own field was read before a write and after it, and the write
produced one audit row:

`%
text
before   <input name="support_contact" value="">
POST     /admin/site/state -> 200
after    <input name="support_contact" value="support-2026@acme-gateway.test">

id | actor_id                           | action                   | target_kind | target_id | created_at
3  | 41af585bdb028afe8dc6bc1e1b1a6b53 | public_site_state_update | instance    | singleton | 2026-12-11 11:51:06
`%

The stored row agreed with the form: `public_site_state.support_contact`
held `support-2026@acme-gateway.test`, with `revision` 2 and
`updated_by` the administrator's id.

### The upgrade path from the baseline schema

The additive migration was exercised on a database the baseline build
created. The pre-change binary at `23e5638f` was run against a fresh
database; that database's migration census was 85 and its
`public_site_state` had no `support_contact` column. The implementation
build at `2e9a1a6f` was then started against that same database: the
census moved to 86, the column appeared, and nothing else in the schema
changed.

Every page the baseline rendered still rendered. Sixteen public and member
pages and six console paths were fetched from the baseline build and from
the upgraded build, signed in as the same member and the same
administrator:

`%
text
public and member pages   16 of 16 still answer 200 with the same title
console paths              6 of 6 still answer with the same status and title
                           (five pages answer 200; /admin answers 404 in both)
`%

The bodies differ in exactly three ways, all of them expected: the
canonical and social URLs carry each instance's own port, the page gained
the one new stylesheet rule the member request log needs, and the member
navigation gained its three new destinations. Apart from those, the member
pages differed only in the per-session sign-out nonce.

### The guard, proven non-vacuous

The guard was not merely green. Two deliberate perturbations were made and
reverted:

`%
text
baseline                                   4 passed
the service state carries provider_id      1 failed, 3 passed
the rendered page names provider_id        1 failed, 3 passed
restored                                   4 passed
`%

The first perturbation added a provider identifier to the service-state
projection, and the guard failed with `the member service state must not
carry provider_id`. The second named a provider identifier in the rendered
page, and the guard failed with `the member support page must not name
provider_id`. Both perturbations were reverted, and the working tree was
confirmed clean afterwards.

Not verified: the page was not exercised against an instance whose
aggregation reports a degraded state, so the reason-code line was read in
the code and in the captured markup but not seen rendered; and a member's
session was not revoked between the write and the read. The console field
was exercised on two instances — the live instance and the upgraded
baseline instance — so it is not bound to one deployment, but the two
writes were not compared field for field.

## 5. Invariant review

- The stored public site content remains one table with one singleton.
  `rust/src/public_site_content.rs:157` puts the value on the existing
  state, and the migration adds a column rather than a table.
- The stored value is operator-authored, bounded, and validated in Rust.
  `rust/src/public_site_content.rs:730` enforces the bound and
  `rust/src/public_site_content.rs:1378` enforces the shape.
- Every console write stays CSRF-checked, administrator-fenced, audited,
  and redirecting. The field was added to the existing `/admin/site` form,
  so it inherited that route's fence and audit actor rather than a new one.
- The member page names no provider, no upstream account, no model owner,
  and no request, and publishes no count.
  `rust/src/server/member_surface.rs:1490` states the allowlist in the
  code and the tooling guard pins it.
- The service state is read from the existing aggregation, with no probe,
  poller, or background task. `rust/src/server/member_surface.rs:1510`
  reads the snapshot the readiness check already computes.
- The public site's route vocabulary, page vocabulary, figures, and
  disclosure boundary are unchanged. `rust/src/server/mod.rs:1629` mounts
  the route inside the operator-public block.
- The member surface stays server-rendered and script-free.
- The public surface's pixel design system stays code-owned. The page uses
  the existing shell and the existing palette; no colour, font, or raised
  element was added.
- No secret reaches the page, the log, or a diagnostic. The projection is
  drawn from an aggregation that is already secret-free.
- Session, CSRF, transport, origin, and throttle rules are unchanged. The
  route sits behind the existing session gate.

## 6. Failure and recovery review

- Duplicate delivery: a repeated console write replaces the single stored
  value. There is no append, no history, and no second row.
- Idempotency: writing the same value twice leaves the same value. An
  empty submission clears it, which is the one behaviour that is not a
  no-op, and it is the documented one.
- Cancellation races: the write is a single transactional update on the
  singleton. There is no partial persistence state, because there is one
  column and one revision.
- Restart: the value is durable in SQLite, so a restart loses nothing.
- Malformed input: a value that is neither an email address nor an
  absolute http(s) URL is refused by the Rust layer, and a value longer
  than 2048 bytes is refused by both the Rust layer and the column
  constraint.
- Read failure: the page states that the declared contact could not be
  read. It never renders an empty contact as if the operator had declared
  none, because the two states are distinct.
- Unauthorised input: the member cannot write the value; the write lives
  behind the administrator fence of the existing console route.

## 7. Migration and compatibility review

The migration is additive and nullable:
`rust/assets/db/migrations/0086_public_site_support_contact.sql:6` adds one
column with no default, so an upgraded instance reads a null contact and
renders the absent state. The migration census moved from 85 to 86 in
`rust/src/db/migrations.rs`, in `rust/assets/runtime-manifest.json`, in
`rust/assets/db/migrations/checksums.json`, and in the two compatibility
tests that pin the census and the `public_site_state` column list.

The upgrade path was run rather than argued: a database the baseline build
created was carried from census 85 to 86 by the implementation build, and
every page the baseline rendered still rendered afterwards, as section 4
records.

No protocol changed: no wire format, no header, no query parameter, and no
public response changed. No configuration leaf was added; the contact is
operator-stored state, like the rest of the site's appearance. The console
route, its fence, and its audit actor are the ones that already existed.

There is no rollback path for the column itself: a downgrade would leave an
unused nullable column, which is harmless because the older build ignores
it. The rollback limit is therefore the schema, not the data.

## 8. Security review

- Authentication: the member route is behind the existing session gate;
  the console write is behind the existing administrator fence.
- Disclosure: the page's service state is an allowlist of five fields
  (`rust/src/server/member_surface.rs:1490`), and the struct it reads also
  carries a model count, two account counts, a version, and an address.
  The tooling guard fails if a forbidden field reaches the page.
- Secret handling: the stored value is operator-authored contact text. It
  is bounded, shape-checked, and escaped when it is rendered.
- Injection: the contact is rendered through the existing escaping helper
  (`rust/src/server/member_surface.rs:1597`), and an absolute URL is
  rendered as a link rather than concatenated into markup.
- Privilege bounds: the member page reads one row of one singleton. There
  is no enumeration and no caller-controlled input at all.
- Denial of service: the page performs one bounded read and no outbound
  probe, so there is nothing to amplify.
- Audit: the console write produces the same audit row as every other
  write to that editor.

## 9. Documentation and operations

- `CHANGELOG.md` records the member's support and service-state surface.
- `AGENTS.md` records the convention that the member's support page reads
  an allowlist and names no provider, no upstream account, and no count.
- `architecture/overview.md` records the new route and its profile gate.
- `docs/deployment.md` records that the operator declares the contact from
  the console and that the route is mounted only under an operator-public
  profile.
- `plans/subsystems/persistence-roadmap.md` carries the migration census
  change from v85 to v86.
- Guards: `tests/tooling/test_member_support_surface.py` pins the
  allowlist, the projection, the bound, and the singleton;
  `tests/tooling/test_public_site_member_surface.py` pins the member
  surface's own shape.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The reason-code line was never seen rendered, because the live instance's aggregation never reported a degraded state | The degraded rendering is argued from the code, not observed | A follow-up on an instance with a failing provider would close this |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 056 is closed, and the next dependency may proceed. The
milestone's exit conditions are met, the migration is additive, and no
published figure, public route, incident store, outbound probe, or
notification was introduced. The deferred work the roadmap records —
incident history, per-model availability, an anonymous-visitor status page,
a ticketing system, and any notification — stays deferred.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M056 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/public-deployment/056-status.md`, and names the milestone in
the closed-milestone summary and in the public-deployment subsystem row;
`plans/subsystems/public-deployment-roadmap.md` moves row 56 from `ready` to
`closed` with the closure-record path; and
`plans/implementation/public-deployment/056-the-members-support-and-service-state-surfaces.md`
moves its status from `ready` to `implemented`.
