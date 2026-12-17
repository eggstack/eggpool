# Public Deployment Milestone 023 — Discovery metadata, discovery artefacts, and an instance-aware public surface

Status: implemented

Repository baseline: `d2559775` (branch `feat/routing-exposure-provider-family-correction`, plus the uncommitted M021 and M022 change sets)

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-23--discovery-metadata-discovery-artefacts-and-an-instance-aware-public-surface`

Applicable ADRs:

- `plans/adrs/ADR-0025-discovery-artefacts-and-one-declared-origin.md`
  (accepted; extends ADR-0019 with the metadata a page needs to be describable)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
- `plans/adrs/ADR-0019-the-public-information-experience.md`

Primary class: capability

## 1. Objective

A visitor, a crawler, and a link preview can describe a public page and find the
instance's own pages: the shell carries a meta description, a canonical URL, and
social tags built from one declared origin; `/site/robots.txt` and
`/site/sitemap.xml` describe exactly what the instance publishes; the
documentation examples name the operator's origin instead of
`https://gateway.example.com`; and every page has a same-origin fallback icon.

## 2. Why this milestone is ready

The public shell, the stored page vocabulary, the code-owned documentation
vocabulary, and the gate list all exist and are guarded. ADR-0025 settles the
origin (one declared leaf, never a reflected header), the two new public paths,
the sitemap's contents, and the same-origin favicon requirement.

## 3. Current implementation evidence

- `rust/src/server/public_site.rs::render_shell` emits a charset, a viewport, a
  title, the favicon link, and the stylesheet — no description, canonical, or
  social tag.
- `rust/src/server/middleware.rs::is_public_site_path` holds nine exact
  literals plus the two asset prefixes.
- `rust/src/public_site_content.rs` holds the eight stored page slugs and the
  appearance state; `rust/src/public_site_docs.rs` holds the six code-owned
  topics whose examples name `https://gateway.example.com`.
- `rust/src/config.rs` already carries `[registration].base_url`, the one
  origin an operator declares.

## 4. Invariants that must not regress

- The two new paths join the existing operator-public gate and never enter
  `is_unconditionally_public`; `local` serves neither.
- No request header, query value, or visitor-supplied path reaches a published
  URL.
- The stored page vocabulary stays at eight slugs and the documentation
  vocabulary at six code-owned topics.
- The sitemap lists only mounted pages.
- The content security policy stays `img-src 'self'`; the fallback icon is
  same-origin.
- No migration and no new configuration leaf.

## 5. Scope

In scope: the shell metadata, the two discovery documents, instance-aware
documentation examples, the fallback icon, and the guards and documentation.

Out of scope: per-page stored descriptions, operator-editable social images,
structured data (`application/ld+json`), hreflang, and any analytics or
verification token a crawler might ask for.

## 6. Required production changes

1. `rust/src/server/public_site.rs` — description, canonical, and social tags in
   `render_shell`; the `robots` and `sitemap` handlers; the fallback icon.
2. `rust/src/server/mod.rs` and `rust/src/server/middleware.rs` — the two exact
   public paths.
3. `rust/src/public_site_docs.rs` — the placeholder domain becomes a
   substitution point.
4. `rust/src/public_site_content.rs` — the origin accessor both the shell and the
   sitemap read.

## 7. Ordered work packages

A — Shell metadata: description from the page subtitle or the intro, canonical
and social tags only when an origin is declared.
B — Discovery artefacts: `robots.txt` and `sitemap.xml` over the mounted
vocabulary, gated by the existing profile.
C — Instance-aware documentation: substitute the declared origin; stay neutral
when unset.
D — Fallback icon, guards, documentation, and closure.

## 8. Failure, cancellation, restart, contention semantics

Both documents are rendered from code-owned data and read no database row, so
neither can fail into a 500. A missing origin omits the sitemap and the URL tags
rather than guessing. No new task, lock, cache, or writer is introduced.

## 9. Compatibility and migration

No migration and no new configuration leaf. An instance that already declared
`[registration].base_url` gains every artefact at once; one that did not gains
the description and the fallback icon and can opt in with the leaf it already
has.

## 10. Required tests

- Unit: the sitemap carries exactly the mounted vocabulary and no console or API
  path; robots disallows the console; a missing origin omits the URL tags.
- Integration: both documents 200 under an operator-public profile and unmounted
  under `local`; a page carries description, canonical, and social tags when the
  origin is set and omits the URL tags when it is not.
- Tooling guard: the two paths are exact literals and are absent from
  `is_unconditionally_public`; no `Host` read reaches a URL; the documentation
  source names no placeholder domain.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

`docs/api-reference.md` (the two new public paths), `docs/deployment.md` (the
declared origin and what each artefact needs), `architecture/overview.md`,
`architecture/deep-dive-dashboard.md`, `CHANGELOG.md`, and `AGENTS.md`.

## 13. Acceptance criteria

- A public page carries a meta description, and carries a canonical and social
  tags only when an origin is declared.
- `/site/robots.txt` and `/site/sitemap.xml` answer under an operator-public
  profile, name only published pages, and are not mounted under `local`.
- The sitemap's URLs are absolute and its set equals the mounted page set.
- Documentation examples name the declared origin, or no domain at all.
- Every page has a same-origin fallback icon under the unchanged policy.
- The full matrix is green.

## 14. Stop conditions

Stop and record rather than proceed if: a canonical would have to come from a
request header; the sitemap would have to list a page the instance does not
mount; a new configuration leaf would be needed alongside
`[registration].base_url`; or the fallback icon would require widening the
content security policy.

## 15. Closure evidence required

A closure record at `plans/closure/public-deployment/023-status.md` with the
requirement-to-evidence matrix, the two documents' contents, the verification
results, the disclosure review, and the registry and roadmap disposition.

## 16. Handoff notes

The riskiest part is the origin: every absolute URL must come from the one
declared leaf, and a missing origin must remove a tag rather than produce a
relative one. The second hazard is sitemap drift: generate it from the mounted
vocabulary, never from a second list.
