# ADR-0025: Discovery artefacts, one declared origin, and instance-aware public metadata

Status: accepted

Date: 2026-12-04

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
- `plans/adrs/ADR-0019-the-public-information-experience.md`
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`

## Context

The public surface has no discovery artefacts and no absolute identity. A public
page carries a title and a favicon, and nothing else a crawler or a link preview
can use: no meta description, no canonical URL, no social tags, no `robots.txt`,
and no `sitemap.xml`. The code-owned documentation examples name
`https://gateway.example.com`, a host that belongs to no instance, so an operator
who reads them has to substitute their own domain by hand in every example.

Three questions decide the shape of the fix.

**Where does an absolute origin come from?** The instance has no public base URL
of its own. `[registration].base_url` is the one origin an operator already
declares, and it exists exactly for links the instance must build itself.
Reflecting the request's `Host` header is the alternative, and it is the wrong
one: the header is caller-controlled, so a canonical emitted from it is a
cache-poisoning vector for every proxy in front of the instance, and an
unauthenticated page is the last place to trust it.

**Which paths may exist without a session?** Robots and sitemap are unauthenticated
documents by nature. They belong under the existing `/site` gate, which is
profile-gated and kept out of `is_unconditionally_public`, so a `local`
instance serves neither.

**Can a favicon fallback be a data URI?** No. The public content security policy
is `img-src 'self'`, so a `data:` icon would be blocked by the very policy that
keeps the surface script-free. The fallback must be same-origin.

## Decision drivers

- A crawler or link preview must be able to describe the page without a session.
- Nothing caller-controlled may become a published URL.
- The public gate must not widen: `local` serves no new path.
- The sitemap must not advertise a page the instance does not publish.
- Documentation examples must name the operator's instance, not a placeholder
  domain, without inventing one when the operator declared none.
- No new configuration leaf: the origin already exists in `[registration]`.

## Considered options

**Option A — reflect the request `Host`.** Needs no configuration and always
works. Rejected: it makes an untrusted header a published fact and a proxy cache
poisoning vector.

**Option B — add `[public_site].base_url`.** Explicit and symmetric with the
other public knobs. Rejected: it duplicates `[registration].base_url`, and two
leaves that must agree is a failure mode, not a feature.

**Option C — one declared origin from `[registration].base_url`, with every
absolute artefact omitted when it is unset.** Chosen.

**Option D — keep the documentation placeholder.** Rejected: it is the single
most visible lie on the surface today.

## Decision

1. **Discovery artefacts are code-owned documents.** `/site/robots.txt` and
   `/site/sitemap.xml` are rendered by the server, not stored and not operator
   uploads. Their paths are exact literals in
   `server/middleware.rs::is_public_site_path` and never enter
   `is_unconditionally_public`, so they exist only under an operator-public
   profile.
2. **One origin.** When `[registration].base_url` is configured it supplies the
   origin for canonical links, social URLs, the sitemap, and documentation
   examples. When it is not, the page emits the meta description alone, the
   sitemap is neither served nor advertised, and documentation examples stay
   host-neutral. No new configuration leaf is added.
3. **No caller-controlled URL.** The `Host` header is never reflected into a
   canonical, a social tag, a sitemap, or a robots line. A missing origin
   produces a missing tag, never a guessed one.
4. **`robots.txt` allows the public pages and disallows the rest**, and
   advertises `Sitemap:` only when an origin is configured. It never names the
   console, the API, or an asset route.
5. **`sitemap.xml` lists only what the instance publishes**: the eight stored
   page slugs that are mounted, the documentation index, and the six code-owned
   topics, each as one absolute URL. An instance with no origin serves no
   sitemap, because a sitemap of relative URLs is invalid.
6. **Documentation examples become instance-aware** by substituting the declared
   origin at render time. The documentation vocabulary and its storage do not
   change: the topics stay six code-owned strings.
7. **The favicon fallback is same-origin.** An embedded default is served from
   the existing `/site/static/favicon/{digest}` route under a fixed code-owned
   digest, so the content security policy keeps `img-src 'self'` and no data URI
   enters the surface.

## Consequences

- An instance that declares no `base_url` gains the meta description and the
  favicon fallback only. That is a real limitation, and it is the price of never
  publishing a guessed origin.
- Canonical and social tags become correct only when the operator's declared
  origin matches the host visitors use. A mismatch is an operator configuration
  error that the documentation states, not something the server can detect.
- Robots and sitemap are two more exact public paths, so the public path
  vocabulary grows from nine to eleven literals in one place, with a test for
  each.
- The sitemap must stay in step with the mounted page set. It is generated from
  the same vocabulary the pages are rendered from, so it cannot drift.

## Compatibility and migration

No migration, no stored state, and no new configuration leaf. An instance that
already set `[registration].base_url` gains canonical, social, sitemap, and
instance-aware documentation immediately. An instance that did not gains the
description and the fallback icon, and can opt into the rest by setting the leaf
it already has.

## Security and reliability implications

- Two unauthenticated documents join an existing gated group; neither reads
  stored content, a secret, or a database row, so neither can fail into a 500.
- Neither document echoes a request header, a query parameter, or a path the
  visitor supplied.
- `robots.txt` disallows the console, the API, and the asset routes explicitly
  rather than relying on a crawler's default.
- The content security policy is unchanged: the favicon fallback is same-origin,
  and no script or third-party asset is added.

## Verification

- Unit tests: the sitemap contains exactly the mounted vocabulary and no console
  or API path; robots disallows the console; a missing origin omits canonical,
  social, and sitemap rather than inventing one.
- Integration tests: both documents answer 200 under an operator-public profile
  and are not mounted under `local`; a page carries the description, the
  canonical, and the social tags when the origin is configured, and omits the URL
  tags when it is not.
- Guard tests: neither path enters `is_unconditionally_public`; no `Host`
  header reaches a URL; the documentation source names no placeholder domain.
- Documentation: `docs/api-reference.md`, `docs/deployment.md`,
  `architecture/deep-dive-dashboard.md`, `CHANGELOG.md`, and `AGENTS.md`.

## Supersession

This record extends ADR-0019's page description with the metadata a page needs to
be describable, and it changes no disclosure boundary: the same facts stay
forbidden, the same gate stays in force, and the surface stays script-free.
