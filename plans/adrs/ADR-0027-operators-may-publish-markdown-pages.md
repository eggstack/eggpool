# ADR-0027: Operators may publish Markdown pages on the public site

Status: accepted

Date: 2026-12-06

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (**decision 2 is superseded by this record**, and the deferral of free-form
  pages and Markdown in its neutral section is withdrawn — every other decision
  and assumption stays in force)
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (code-owned documentation; **decision 8 is refined by this record** for one
  namespace, and its decision 3 stays in force — the documentation section
  remains code-owned)
- `plans/adrs/ADR-0025-discovery-artefacts-and-one-declared-origin.md`
  (the declared origin and the sitemap; unchanged by this record, and the
  operator's pages are published through the same origin)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (the public design system; unchanged by this record)

## Context

ADR-0017 made the public site's eight pages console-editable and fixed their
vocabulary: an operator edits the fields of a page that already exists, and
an operator cannot create, rename or delete a page. Its Option D — "operator-
authored pages with a safe markdown subset" — was considered and rejected on
three grounds: it lifted the roadmap's general-purpose-CMS non-goal, it widened
the stored-content surface a public renderer must escape, and it asked for a
Markdown parser the runtime did not otherwise need. ADR-0019 then made the
documentation section code-owned and recorded that operator-editable
documentation pages stay out of scope.

Operator direction on 2026-12-06 asks for the opposite: the administrator
must be able to add arbitrary pages in Markdown format, with a simple editor.
The need is a real one. An instance that serves the public internet has
content its operator wants to publish — a migration guide, a model-specific
note, a status explainer, a partner integration page — and today there is
nowhere to put it except one of the eight fixed pages, whose bodies are
bounded plain text of at most four thousand characters.

The three grounds of the original rejection each have an answer now, and the
answers are what this record decides.

**The CMS non-goal.** The roadmap's non-goal was a general-purpose CMS with
unbounded customisation. This record does not build that. A page is a title,
a summary, a Markdown body, and four flags. There is no template, no
per-page styling, no custom route, no theme, no script, and no widget. The
surface stays a bounded content surface with a wider page vocabulary.

**The escaping surface.** The rejection assumed a Markdown parser would widen
what the renderer must escape. This record instead defines the subset as
code-owned and closed: the parser recognises a fixed set of constructs and
escapes everything else, so a stored body still cannot carry markup. The
renderer emits a fixed list of tags and no attribute the operator controls.
The parser is a few hundred lines of pure code with no dependency.

**The parser.** The runtime has no Markdown parser. This record adds one, and
the runtime has exactly one: a bounded subset, in the codebase, with its own
tests.

## Decision drivers

- An operator must be able to publish a page of their own without a release
  and without a configuration file.
- The public surface is unauthenticated, so a stored body must never be able
  to carry markup, a script, or an off-site request the operator did not
  intend.
- The code-owned documentation section must stay code-owned, because it
  describes the runtime's own contract.
- The public route predicate stays exact where it can be, and where it cannot,
  it stays bounded.
- No configuration leaf, and no new disclosure.

## Considered options

### Option A — Extend the eight stored pages with Markdown bodies

Change `public_site_pages` so its body column holds Markdown and add slugs
to its `CHECK` constraint.

This reuses the existing store and the existing editor, and it is the
cheapest option. It also puts operator-authored technical pages in the same
table as the fixed marketing copy, and it requires a migration that rebuilds
the table with a wider `CHECK`, which is the append-only pattern this
subsystem already avoids where it can. Rejected.

### Option B — A separate store for operator pages

A second table, a second editor section, a second audit path.

This keeps the fixed vocabulary intact and gives the new content its own
schema, which is what a Markdown body needs: a body far larger than four
thousand characters, a navigation position, and visibility flags. It costs a
second store, which ADR-0019's Option B rejected for documentation — but the
reason it rejected a second store there was that documentation should be
code-owned. Here it is the opposite: the content is operator-owned by
direction, and a separate store is what keeps it from contaminating the fixed
vocabulary. Chosen.

### Option C — Store the rendered HTML

The operator writes Markdown, the server renders it once, and the store keeps
the HTML.

This makes the store the escaping surface, which is exactly what ADR-0017
refused: a stored body a renderer has to trust. Rejected.

### Option D — Let the operator set arbitrary CSS or raw HTML

Rejected. Both defeat the contrast floors by construction and both hand an
unauthenticated surface an injection surface. The subset is the whole point.

### Option E — A prefix rule that makes every future route public

Rejected. ADR-0019 decision 8 recorded that a prefix rule would make every
future `/site` route public by accident. This record's namespace rule is
bounded instead: it names one prefix, requires exactly one segment after it,
and requires that segment to match the slug grammar.

## Decision

### 1. Operator pages live in their own table

A new table, `public_site_markdown_pages`, holds one row per operator page:
the slug, a title, a summary, the Markdown body, an enabled flag, a
navigation flag, a navigation position, and the audit columns. The eight
stored pages are untouched, and their table, their `CHECK` constraint, and
the `PAGE_SLUGS` constant are unchanged.

Every field is bounded in SQL and again in Rust. The body is bounded at
twenty thousand characters, which is five times the plain-text page body and
is what a page of prose needs.

### 2. The Markdown subset is code-owned, closed, and escaping

The parser recognises headings, paragraphs, fenced code blocks, unordered and
ordered lists, block quotes, horizontal rules, pipe tables, and the inline
forms for bold, italic, code, links, images, autolinks and hard line breaks.
Everything it does not recognise is escaped text. Raw HTML in a stored body is
never passed through.

The renderer emits a fixed list of tags and no attribute the operator
controls beyond a validated URL and a generated heading id. It never emits a
script, a style, an event handler, a form, or a comment.

A link URL is accepted only when it is an absolute `http` or `https` URL, a
`mailto:` URL, a same-origin relative path, or a fragment. A URL carrying a
control character, a whitespace other than its surrounding spaces, or any
other scheme is refused, and a refused URL renders as text with no anchor at
all. An image URL is accepted only when it is a same-origin relative path,
because the public policy is `img-src 'self'` and an external image would be
refused by the browser anyway.

### 3. The pages live in their own namespace

An operator page is served at `/site/pages/{slug}`. The namespace is
separate from the fixed pages, which are at their own paths, and from the
code-owned documentation, which is at `/site/docs`, so no operator page can
shadow either.

A slug is a lower-case kebab-case token of at most sixty-four characters. The
reserved slugs — the eight fixed pages, `docs`, `pages`, `register`,
`verify`, `recover`, `reset`, `invite`, `static` and the discovery
artefacts — are refused, so a page can never take a path the router already
owns.

### 4. The public predicate stays bounded

The public path predicate keeps naming the fixed pages and the documentation
paths as exact literals. The operator namespace is one bounded rule: the path
begins with `/site/pages/`, the remainder is exactly one segment with no
slash in it, and that segment matches the slug grammar. A request for
`/site/pages/`, for `/site/pages/a/b`, or for `/site/pages/Bad` is not a
public path, so it is refused by the same gate as any other unauthenticated
path rather than answered.

The predicate stays behind the operator-public profile check and before the
access-state read, and the namespace never enters the profile-blind
unconditional-public list.

### 5. The documentation section stays code-owned

ADR-0019 decision 3 is unchanged. The six documentation topics remain
compiled into the binary, their seven paths remain exact literals, and no
migration creates a table for them. An operator page is the operator's own
content; it is not a documentation topic, it never appears in the
documentation index, and it cannot contradict the instance's own contract by
being presented as the contract.

### 6. Visibility is the operator's, in three places

A page is served when it is enabled. A page appears in the public navigation
only when the operator asks for it, and the navigation lists at most eight
operator pages so a large set cannot crowd out the fixed links. A page
appears in the footer when it is enabled. An enabled page appears in the
sitemap, built from the stored rows rather than from a second list, and its
canonical and social URLs come from the same declared origin every other
absolute URL comes from.

### 7. The console is the editing surface

The site editor gains a pages section: a list of the operator's pages with
their flags and their public URL, a create form, an edit form for one page, a
delete action, and a server-rendered preview of the Markdown that is written
before it is published. The preview renders through the same parser and the
same renderer the public page uses, so what the operator sees is what a
visitor gets.

Every write is administrator-fenced, session-CSRF-checked, audited in the
same transaction as the change, and bounded before it is written.

### 8. Everything the public surface already guarantees stays

The three public gates, the front door, the content security policy, the
disclosure boundary, the statistics read budget and its two fixed windows, the
script-free posture, the absence of a third-party asset, the fixed
vocabulary's own table, and `local` behaviour are all unchanged. No
configuration leaf is added.

## Recorded assumptions

- An operator running a public instance wants to publish pages of their own
  without a release, and wants them to look like the rest of the site.
- A Markdown subset with a closed tag set is a safe way to give an operator
  rich content without giving a public renderer markup to trust.
- The fixed eight pages and the code-owned documentation answer different
  needs, so they stay where they are.

## Consequences

### Positive

- An operator can publish and withdraw their own pages from the console, live.
- The public surface gains a content surface that matches what a developer
  audience expects to find.
- The stored body still cannot carry markup, so the escaping property ADR-0017
  established is preserved.

### Negative

- The public surface gains one store, one editor section, one route namespace
  and one migration.
- The public path predicate gains one bounded rule that is not an exact
  literal, which is why ADR-0019 decision 8 is refined rather than left
  alone.
- The runtime gains a Markdown parser, which is the cost ADR-0017's Option D
  named.

### Neutral or deferred

- The code-owned documentation section is unchanged, and an operator page
  never appears in the documentation index.
- Per-page theming, custom templates, custom routes, embeds, and a
  file-upload surface stay out of scope.
- A page's summary is the operator's own sentence; the parser never invents
  one.

## Compatibility and migration

One additive migration creates `public_site_markdown_pages` and its indexes.
No existing table is rebuilt, no row is rewritten, and no configuration key
is added or removed.

An instance upgraded from the previous release renders exactly the page it
rendered before, because the new table starts empty and the fixed pages, the
documentation section, and the front door are untouched. `local` mounts no
public route and reads no operator page.

The public route set gains one namespaced route. A path under it that names
no existing page answers the same not-found page as any other unknown path.

## Security and reliability implications

The public surface stays unauthenticated under an operator-public profile and
stays behind the same three gates. The namespace rule is bounded, so the
predicate cannot be widened by accident into a rule that makes every future
route public.

A stored body is Markdown, and the renderer escapes everything it does not
recognise, so a console writer cannot inject script, markup, an event
handler or a form into a public page. A link URL is validated against a
closed scheme list and a refused URL renders as plain text; an image URL must
be same-origin, which the `img-src 'self'` policy already enforces. The
public content security policy is unchanged, so a page executes no script
even if the renderer were wrong.

The console writes are administrator-fenced, session-CSRF-checked, audited in
the same transaction as the change, and bounded in SQL and in Rust. A slug is
validated against a grammar and a reserved list, so a page can never take a
path the router already owns.

The public read cost is one bounded query for the page rows and one for the
page itself, on the same path the site already reads its stored content.

## Verification

- A Rust unit test proves that raw HTML in a stored body is escaped and never
  passed through, that a `javascript:` link renders with no `href`, that a
  protocol-relative and a `data:` URL are refused, and that the renderer
  emits no tag outside its closed list.
- A Rust unit test proves that a heading becomes an `h2`, that duplicate
  headings get distinct ids, that a fenced code block is verbatim, and that a
  pipe table renders with header cells.
- A Rust integration test proves that an operator page is served
  unauthenticated under an operator-public profile, that a disabled page is
  not, that a closed profile serves neither, and that an unknown slug answers
  not found.
- A Rust integration test proves that the console write is refused without a
  session token and from a non-administrator, that a valid write is audited,
  and that the rendered page reflects the stored Markdown.
- A tooling guard proves the operator pages live in their own table, that the
  fixed vocabulary and its `CHECK` constraint are unchanged, that no
  documentation table exists, and that the namespace rule is bounded to one
  segment.
- A tooling guard proves the sitemap is built from the stored rows rather than
  from a second list.

## Supersession

This record supersedes **ADR-0017 decision 2** (the fixed eight-page
vocabulary) and withdraws the ADR-0017 deferral of free-form pages and
Markdown, and it refines **ADR-0019 decision 8** (every new public path is an
exact literal) for the one operator-page namespace.

ADR-0017 decisions 1, 3, 4, 5, 6, 7, 8, 9 and 10 stay in force, and so does
its recorded assumption that the operator edits a fixed page set. ADR-0019
decision 3 stays in force: the documentation section is code-owned. Neither
record is rewritten.
