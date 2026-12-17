# Public Deployment Milestone 050 — A comparison the visitor may choose

Status: implemented

Repository baseline: `526bc67d`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-50--a-comparison-the-visitor-may-choose`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md`
  (accepted; decision 6 is the contract this milestone implements)
- `plans/adrs/ADR-0033-the-public-model-and-comparison-pages.md`
  (**decision 3 is qualified**; decisions 2, 5 and 6 remain in force)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (**decision 8 is qualified for the pair only**)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (**decision 2 is qualified for the pair only**)
- `plans/adrs/ADR-0031-a-caller-chosen-public-statistics-period.md`
  (the shape a bounded caller input takes)

Primary class: capability

## 1. Objective

Let a visitor compare any two published models, through two bounded controls
over the published vocabulary and a server-selected default, on one
script-free page at the existing `/site/models/compare` path.

The milestone replaces the server-selected pair with a visitor-selected pair
drawn from the offering. It does not add a period selector to the comparison,
a free-text field, a path-based pair, or a comparison of more than two models.

## 2. Why this milestone is ready

M049 is its hard dependency: the published set and the directory exist.
ADR-0036 is accepted and qualifies ADR-0033 decision 3 and ADR-0024 decision 8
for this pair, in the shape ADR-0031 already established for the period. The
page, its shell, its canonical rule, its read budget, and its methodology
exist; the milestone changes what selects the pair and what the page states.

## 3. Current implementation evidence

- `rust/src/server/public_site.rs::site_model_compare` takes no input: it reads
  the cached period projection, resolves `published_week_models`, and takes the
  first two entries. A query parameter cannot change the pair, by design.
- `rust/src/server/public_site.rs::render_model_comparison` renders a
  figure-by-figure table over `model_week_rows` for each model, a combined
  totals card, and the model methodology. It builds its canonical from
  `/site/models/compare` through `model_page_response`.
- `rust/src/server/middleware.rs::is_public_site_path` admits
  `/site/models/compare` as an exact literal, and
  `is_public_model_page_path` reserves the segment so a model cannot be named
  `compare`.
- The caller-input pattern this milestone follows: the statistics period
  control (`render_period_control`), a native GET form over a closed
  vocabulary, parsed by `requested_public_stats_period`, refused with a
  typed response for an unlisted token, and cache-keyed by the period.
- `rust/src/server/public_site.rs::public_stats_read_admitted` is the peer read
  budget, and `crate::public_stats::cached` is the period cache.

## 4. Invariants that must not regress

- The pair is drawn only from the published set. No free text, fragment,
  additional path segment, or unpublished identifier selects a model.
- An absent, unknown, or repeated identifier resolves to a deterministic
  default; the page never reflects the attempted identifier, and a probe
  produces the same response as a typo.
- The canonical is the unfiltered comparison path, so a parameterized view is
  not indexed as a second page; the sitemap lists one comparison URL.
- The comparison publishes only facts and figures with their window label and
  their one-sentence definition, exactly as a model page does.
- No account, provider, credential, cost-to-serve, member, request identity, or
  error text is published.
- The page stays server-rendered and script-free under the public content
  security policy; the control is a native GET form.
- The read budget, the cache, the profile gate, and the one declared origin are
  unchanged.
- The comparison performs no external fetch and no per-model query fan-out.

## 5. Scope

### In scope

- The two bounded selects and the form markup.
- The pair resolution rule, including its deterministic default.
- The comparison renderer: the fact rows from M048, the week figures already
  rendered, and the shared definitions.
- The canonical and social tags for a parameterized view.
- The read accounting for two models.
- Tests for the resolution rule and the page.

### Explicitly out of scope

- A period selector on the comparison; the page compares the fixed week.
- Comparing more than two models, a matrix, or a ranking table.
- A free-text field, a path-based pair, or a fragment.
- The directory and the page family (M049).
- Any new fact or supply (M048, M051).
- Any caller-controlled state beyond the two identifiers.

## 6. Required production changes

**The control.** One GET form targeting `/site/models/compare` with two
`<select>` elements, each listing the published models in the operator's
order, each marking the current side as selected, and one submit. The form
carries no hidden state, no period, and no other parameter.

**The resolution rule.** Each side resolves independently against the
published vocabulary. A side that is absent, unknown, or equal to the other
side resolves to the first published model not already chosen, in the
operator's order. With two or more published models the rule always yields two
distinct models; with fewer than two the page answers 404, as it does today
when the leaderboard holds fewer than two. The attempted identifier is not
reflected into the page, into a status message, or into a log line that carries
it.

**The page.** The comparison renders the fact rows (display name, author,
context, output, inputs, first seen, price) beside the week figures already
rendered, with the definition for each. The combined totals card and the
methodology stay. The pair's two model identifiers appear as text headings, not
as a link the visitor can edit into an arbitrary path.

**The canonical.** The canonical and the social tags name
`{origin}/site/models/compare` regardless of the parameters, so the
parameterized view is not indexed as a second page. The sitemap keeps its one
comparison URL.

**Read accounting.** One site-content read, one published-set read, one fact
read for two models, one rate read, one cached period read, and at most one
benchmark read for two identifiers. A test pins the count.

**Failure semantics.** An unreadable published set renders the existing
unavailable note; an unreadable statistics projection renders the unavailable
note rather than an empty table; fewer than two published models answers 404.

## 7. Ordered work packages

### Work package A — The pair resolution

Intent: the page can name any two published models, and nothing else.

Required changes: the parser for the two identifiers, the validation against
the published vocabulary, the deterministic default, the no-reflection rule.

Acceptance evidence: tests for both valid, one invalid, both invalid, a
repeated identifier, an unpublished identifier, a percent-encoded identifier,
and a pair that requires the fallback to the second published model; a test
that the attempted identifier is absent from the body.

### Work package B — The control and the renderer

Intent: a visitor can choose the pair without a program.

Required changes: the form, the selects, the fact rows, the shared definitions,
the headings.

Acceptance evidence: a markup test for the form and its selected options; a
page test for a chosen pair; a test that the page carries the definition for
every row; a test that the content security policy is unchanged.

### Work package C — The canonical and the sitemap

Intent: a parameterized view does not become a second indexed page.

Required changes: the canonical rule; the sitemap's single comparison URL.

Acceptance evidence: canonical tests with and without parameters, and with the
origin absent; a sitemap test that the comparison appears once.

### Work package D — Read accounting and documentation

Intent: two models do not cost more reads than the page's budget allows, and
the rule is documented.

Required changes: the read order; the deployment-guide paragraph; the
changelog entry; the agent-file bullet.

Acceptance evidence: a query-count test; the read-budget test; the documents
describing the selects, the default, and the canonical rule.

## 8. Failure, cancellation, restart, contention semantics

- The page reads the cached period projection once; a concurrent visitor shares
  it under the existing single-flight rule.
- A published model withdrawn between the directory and the comparison resolves
  to the default pair rather than to a half-rendered table.
- A reload that changes the offering changes the select's vocabulary on the
  next request; a pair that no longer names two published models falls back to
  the default.
- The page never writes and never triggers a catalog refresh.

## 9. Compatibility and migration

No migration and no stored state. The path, the shell, the canonical origin
rule, the sitemap entry, the read budget, and the cache are unchanged. An
instance that declares fewer than two published models serves 404 at the
comparison, as it serves today with an insufficient leaderboard.

## 10. Required tests

- `rust/tests/public_site_models.rs`: the resolution rule, the fallbacks, the
  no-reflection assertion, the form markup, the canonical, the sitemap, the
  404 for fewer than two published models, and the query count.
- `rust/tests/public_offering.rs`: the vocabulary the control lists.
- `rust/tests/public_model_facts.rs`: the fact rows on the comparison.
- Middleware unit tests: the exact literal and the reserved segment.
- A tooling test under `tests/tooling/` that the canonical is a constant path
  and that no free-text field exists on the page.

Serial: `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- `docs/deployment.md`: the public-site section states the two selects, the
  default pair, the canonical rule, and that the pair is drawn from the
  published set.
- `CHANGELOG.md`: one entry for the visitor-selected pair.
- `AGENTS.md`: the public-site bullet states that the comparison's only
  caller-controlled input is the bounded pair, and that the canonical is the
  unfiltered path.

## 13. Acceptance criteria

- A visitor can choose any two published models and read their facts and their
  week figures side by side.
- An absent, unknown, repeated, or unpublished identifier renders the
  deterministic default and is not reflected.
- The canonical and the social tags name the unfiltered comparison path, and
  the sitemap lists it once.
- Fewer than two published models answers 404.
- The page is script-free, carries a definition for every row, and publishes no
  forbidden fact.
- The read count is fixed and within the existing budget.

## 14. Stop conditions

Stop and report rather than improvise when:

- the pair cannot be bounded to the published set;
- the canonical would have to carry the parameters;
- the control would need a script, a hidden field, or free text;
- the comparison would have to publish a fact M048 does not produce;
- the read count would grow with the number of published models;
- a requested behaviour would compare more than two models.

## 15. Closure evidence required

- The resolution tests, including the no-reflection assertion.
- A served capture of the comparison with a chosen pair and with the default.
- The canonical and sitemap tests.
- The read-count and read-budget evidence.
- The full serial suite, both Clippy shapes, and the tooling suite.

## 16. Handoff notes

- Resolve both sides against the published vocabulary before rendering
  anything; do not pass the raw parameter into the renderer.
- A probe and a typo must be indistinguishable in the response.
- The default pair is deterministic: the first two published models in the
  operator's order, with the fallback rule stated in section 6.
- The comparison compares the fixed week, as today. A period on the comparison
  would be a third caller input and is out of scope.
