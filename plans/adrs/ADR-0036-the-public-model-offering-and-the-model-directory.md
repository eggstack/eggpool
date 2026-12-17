# ADR-0036: The public model offering and the model directory

Status: accepted

Date: 2026-12-09

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0033-the-public-model-and-comparison-pages.md`
  (**decisions 1, 3 and the leaderboard-bound sentences of decision 4 are
  qualified by this record** - decisions 2, 5 and 6 stay in force)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md`
  (**decision 7's deferral ends for the facts this record selects** - every
  other deferred fact stays deferred)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (**decision 8 is qualified for the comparison pair only** - decisions 1-7
  stay in force)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (**decision 2 is qualified for the comparison pair only** - decisions 1 and
  3-8 stay in force)
- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md`
  (decisions 3 and 4 are reused unchanged: attribution, freshness, and the
  rule that a mapping correction reshapes published figures)
- `plans/adrs/ADR-0031-a-caller-chosen-public-statistics-period.md`
  (the precedent: one bounded caller input over a closed vocabulary)
- `plans/adrs/ADR-0025-discovery-artefacts-and-one-declared-origin.md`
  (the sitemap set is extended without changing its decision)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (**decision 5 is qualified**: a new projection selects the new facts it
  publishes; the disclosure boundary itself is unchanged)

## Context

The public site publishes model figures that come from traffic. M042 added a
bounded per-model page family under `/site/models/`, ADR-0033 fixed that
family to the published trailing-week leaderboard, and the fixed comparison
page compares the two busiest models of that leaderboard. The figures are
correct and disciplined, but they answer "which models carried traffic here"
rather than "which models can I use, and how do they compare".

Three facts sit behind that gap.

First, the catalog is a discovery store with a durable per-model policy. An
operator can enable or disable a provider-model pair
(`rust/src/routing_policy.rs::RoutingPolicySnapshot::model_enabled`, rows in
`provider_model_policy`), and the routing owner collapses that policy into
qualified ids (`rust/src/coordinator/endpoints.rs::qualified_model_ids`). The
catalog's own id projection is not that set: `catalog_model_ids` returns every
non-deprecated catalog id through
`rust/src/catalog/cache.rs::ModelCatalogCache::exposed_model_ids`, including a
model whose every pair is disabled.

Second, there is no publication control. Whether a model is described on the
public surface is decided by traffic rank and by catalog existence, which
means an operator cannot say "these are the models I offer" and cannot keep a
model the instance routes internally out of the public site. Nor can the
operator list a model before it has traffic, so a newly offered model has no
page until somebody uses it.

Third, the comparison the site offers is not a comparison a reader can direct.
ADR-0033 rejected a caller-selected pair as caller-controlled state, and that
was the right decision for an unbounded catalog and a permanently discardable
pair selector. The operator-public deployment now has a bounded set it could
offer instead: the models the operator declares. ADR-0031 already established
the shape that makes a bounded input safe, and ADR-0035 extended it.

The reference guide at `/Users/davidbowman/projects/references/eggpool`
(`modelstats_1.png` to `modelstats_3.png` for a model page, `ref_1.png` to
`ref_5.png` for the model-data page) shows what a reader expects: a model's
own page with its context, output, author, and inputs; a directory of models;
and a comparison between two named models. A separate internal review of the
catalog established what the repository can actually supply: identity,
display name, protocol, a durable per-model enable policy, limits that are
re-derived from the provider row or an operator override, tool and vision
support, a provider raw row in `models.source_metadata`, the public tariff
rate, and the model-info store. It also established what the repository does
not supply today: no producer writes benchmark rows, an author, a family, a
license, a release date, or modalities into `model_info_canonical`, and the
external enrichment engine the deep dive describes does not exist in
`rust/src`.

This record decides the publication model that lets an operator declare a
public offering, and the form a visitor's comparison takes. It decides nothing
about admission, authorization, or routing: a model the operator does not
publish is still served to the users entitled to it.

## Decision drivers

- Publication must be a deliberate operator decision, not a side effect of
  traffic rank or catalog membership.
- The published set must be bounded, so the route family, the sitemap, and the
  read budget each keep a fixed ceiling.
- The site must never claim a model the instance would not route. A declared
  model that cannot be served is a configuration fact, not a public promise.
- The catalog may hold many models, including historical and withdrawn ones;
  the public surface lists only what the operator offers.
- A reader who arrives to compare two models must be able to choose them, and
  the choice must be a closed vocabulary rather than free text.
- Every published fact must name what kind of fact it is, and "unknown" must
  remain distinct from zero.
- The surface stays server-rendered and script-free, under one declared
  origin, behind the existing read budget and cache.
- No admission, authorization, or routing semantics change, and
  `/v1/models` keeps its authorized-discovery projection.

## Considered options

### Option A - A declared offering over served models

The operator stores an ordered, bounded list of model ids the instance
publishes. The published set is that declaration intersected with the models
the instance can currently serve. A directory at `/site/models` lists it, a
page exists for each member, and the comparison lets a visitor choose two
members from that vocabulary.

Benefits: publication is explicit and reversible; the set is bounded by a code
constant rather than by traffic; a new model can be described before its first
request; a model the operator routes internally but does not publish stays out;
and the comparison's vocabulary is the same bounded set, so the page cannot
become an unauthenticated catalogue of everything the instance has ever seen.

Costs: one stored table and one console editor; an upgraded instance publishes
no model pages until the operator declares the offering; and the published set
can disagree with a reader's expectation that every routable model is listed,
which the directory must therefore state.

Failure mode: an empty or unreadable declaration publishes no model and no
page, and the directory says so. It never falls back to the catalog.

### Option B - Derive the offering from the existing enable policy

Publish every model that has at least one enabled provider-model pair.

Rejected: the enable policy is a routing control, not a publication control.
It cannot express "served but not advertised", which is exactly the case an
operator on a shared upstream needs, and it would make every internal test
model public the moment it is enabled.

### Option C - A page for every catalog model

Rejected: the catalog retains historical, withdrawn, and probe models, and its
bound is not fixed. ADR-0033 rejected the same shape for the route family, and
this record does not reverse that reasoning.

### Option D - An availability ceiling

Rejected: making publication authoritative for access would turn a public
listing into authorization state. A model omitted from the offering would
become unreachable for ordinary users, so a publication mistake would become
an outage, and the change would reopen per-user policy, admission, and
`/v1/models` semantics. The maintainer directed publication only.

## Decision

Option A is selected.

1. **A declared, ordered, bounded offering.** A stored declaration lists the
   model ids this instance publishes to visitors, in the operator's order.
   Absence of rows means the instance publishes no model. The bound is a
   code-owned constant of at most one hundred ids; a write that would exceed
   it is refused with a typed error. The declaration is never derived from
   traffic, from the catalog, or from discovery, and it is not a configuration
   leaf.

2. **Publication is not admission.** The offering grants nothing and removes
   nothing. Per-user model policy, budgets, routing enablement, account
   health, quotas, and admission are unchanged, no refusal path reads the
   offering, and `/v1/models` keeps its authorized-discovery projection. A
   model the operator publishes for a user who is not entitled to call it is a
   described model that user cannot use, which the page states rather than
   hides.

3. **Published set = declared and servable.** A declared model is published
   only while the instance can serve it: the catalog holds the identity and at
   least one provider-model pair is enabled under the effective routing policy
   snapshot selection consumes. A declared model that is not servable is
   omitted from every public page and reported to the operator as a
   disagreement; the directory states the rule in one sentence.

4. **One served projection.** The servable set is computed once by the routing
   owner from the provider-model keys and the effective policy, and the public
   surface consumes that projection. It must not be re-derived from
   `catalog_model_ids`, which lists every non-deprecated catalog id, and it
   must not be re-implemented beside the routing policy.

5. **A directory and a page per published model.** The public site serves a
   directory at the fixed path `/site/models`, listing every published model
   in the operator's order with a compact fact line, and one page per published
   model. Both derive from the same published set, the directory is the entry
   point, and the set is linked from the navigation and listed in the sitemap.
   This ends ADR-0033 decision 1's leaderboard bound as the family's authority
   and replaces it with the offering bound. ADR-0033 decisions 2, 5, and 6
   remain in force: one bounded segment encodes the model id, the canonical
   comes from the declared origin, and the disclosure boundary is unchanged.

6. **A comparison the visitor may choose.** The comparison page compares two
   models drawn from the published set, chosen through two bounded controls
   over that fixed vocabulary, with a server-selected default. A missing,
   unknown, or repeated identifier falls back to the default pair; no free
   text, fragment, or arbitrary path segment selects a model. This qualifies
   ADR-0033 decision 3 and ADR-0024 decision 8 in the same shape ADR-0031
   decision 3 qualified the period: a bounded input over a closed vocabulary,
   not caller-controlled view state. The page remains one URL, and its
   canonical is that URL without parameters.

7. **Facts carry their class.** Every published fact is one of: this
   instance's measurement (traffic figures), the operator's declaration
   (offering membership and order), the upstream catalog (display name, limits
   and their source, modalities, first-seen time), the operator's author map
   (ADR-0032 decision 3), or a third party's claim (benchmark scores, with
   attribution and age, ADR-0032 decision 5). A fact whose source is unknown is
   published as unknown; it is never published as zero, and no figure is
   averaged or merged across classes.

8. **One author fact.** The operator's `[public_stats].model_authors` map
   remains the single author fact. The directory, the per-model page, and the
   author share read it through one projection, and a cache that holds a
   projection of it carries the map's value in its identity, as ADR-0032
   decision 4 and the M046 correction require.

9. **Bounded, single-read, script-free.** The directory and the pages read one
   bounded set of rows rather than one query per model, respect the existing
   public read budget and cache, and stay server-rendered and script-free under
   the public content security policy. Canonical and social URLs use the one
   declared origin. The directory's control for the comparison pair is a native
   GET form, and the surface runs no program.

10. **Excluded facts stay excluded.** Per-model unique users, per-model
    retention, per-model geography, cost, session shape, request identity,
    account, provider, credential, and member facts are not published by this
    record. They remain deferred under ADR-0029 decision 7 and need their own
    record. A benchmark score is published only from the model-info store,
    with no fetch on the public read path.

## Consequences

### Positive

- An operator can state which models the instance offers, and a visitor can
  read that statement.
- A model can be described before its first request, and a model the operator
  routes internally can stay unpublished.
- The directory and the pages share one bounded set, so the route family, the
  sitemap, and the read budget keep fixed ceilings.
- The comparison becomes useful without becoming caller-controlled state: the
  vocabulary is the published set, and the default is the server's choice.
- Every fact states its class, so a visitor can tell a measurement from an
  operator decision from a third party's claim.

### Negative

- An upgraded instance publishes no model page until the operator declares the
  offering; the console offers a bounded bootstrap and the deployment guide
  states the step.
- The published set can be smaller than what the instance serves, so a visitor
  may not see a model they could use if they knew its identifier. The
  directory states that it lists what the operator publishes.
- The offering is a second durable fact beside traffic, so an operator can
  publish a model and forget it; the console shows the published set with the
  servable disagreement it holds.

### Neutral or deferred

- The statistics page, its eight periods, its stores, its figures, its read
  budget, and its cache are unchanged.
- `/v1/models`, discovery, admission, routing, and per-user policy are
  unchanged by this record.
- Per-model unique users, retention, geography, cost, and session facts stay
  deferred.
- An external benchmark or metadata supply stays deferred. This record
  publishes what the instance holds; a milestone that gives the store a
  producer is separate.

## Compatibility and migration

One additive migration creates the offering table; it seeds no rows. No
configuration leaf, no second singleton, and no change to an existing table.

An upgraded instance therefore publishes no model page and no directory entry
until an operator declares the offering. The console editor offers a bounded
"add every currently served model" action so the upgrade is one deliberate
step rather than a retyping exercise, and `docs/deployment.md` and
`CHANGELOG.md` state the step. The existing `/site/models/<id>` and
`/site/models/compare` paths keep their shapes and their bounded segment
rule; what changes is the set that populates them.

A declared model whose provider-model pairs are all disabled, or whose catalog
identity is withdrawn, is filtered at read time rather than deleted, so a
temporary routing change does not destroy the operator's declaration.

## Security and reliability implications

- The surface stays unauthenticated. Every published fact is either already
  public on the statistics page, already public on the pricing page, or
  operator-declared. No account, provider, credential, cost-to-serve, member,
  request identity, or error text reaches a page.
- A declared identifier is validated as a known catalog id at write time and
  re-validated at read time. A segment that does not name a published model
  receives the uniform unknown-model response and is not reflected.
- The comparison pair is looked up in the published vocabulary. An unknown,
  repeated, or missing identifier falls back to the server-selected pair, so
  the page cannot be used to probe an unpublished identifier: a probe and a
  typo produce the same page.
- Mutation is administrator-fenced, CSRF-checked, and audited through the
  existing console path; the CLI read is secret-free.
- The directory and the pages reuse the existing public read budget and the
  per-period cache. A new fact that reaches a cached projection joins that
  projection's identity, so a corrected author or offering membership reaches
  the page on the next request rather than at lifetime expiry.
- The offered set is bounded, so a declared list cannot become an
  amplification vector on a public route.

## Verification

- Unit tests prove the published set is the declaration intersected with the
  servable projection, that an empty declaration publishes nothing, that a
  declared model with every pair disabled is omitted, and that an undeclared
  servable model is not published.
- Store tests prove the bound refuses the over-limit write with a typed error,
  that the operator's order round-trips, and that a write and its audit row
  land in one transaction.
- Route tests prove `/site/models` is an exact public literal, that the bounded
  per-model segment rule is unchanged, that an unlisted model answers with the
  uniform unknown-model response, and that the directory is not mounted under
  a closed profile.
- Comparison tests prove a pair drawn from the published set renders, that an
  unknown, repeated, or missing identifier renders the default pair, and that
  the canonical omits the parameters.
- Read tests prove the directory issues a bounded number of queries
  independent of the published-set size, and that the page stays script-free
  under the public content security policy.
- Disclosure tests prove no account, provider, credential, cost, member, or
  request-identity fact reaches the directory, a model page, or the
  comparison.
- The full serial workspace suite, strict Clippy with and without default
  features, and the tooling suite pass for each implementation.

## Supersession

This record rewrites no accepted record.

It qualifies **ADR-0033** in three places: decision 1's leaderboard bound is
replaced by the declared offering bound; decision 3's server-selected pair
becomes a visitor-selected pair over the published vocabulary with a
server-selected default; and decision 4's sitemap bound follows the same set.
ADR-0033 decisions 2, 5, and 6 remain in force.

It qualifies **ADR-0024 decision 8** and **ADR-0028 decision 2** for the
comparison pair only, in the shape ADR-0031 and ADR-0035 already established
for the period: a bounded control over a closed vocabulary is not
caller-controlled view state.

It ends **ADR-0029 decision 7**'s deferral for the facts this record selects -
each published model's own page, the directory, the comparison, and the facts a
reader needs to compare - and for nothing else.

It qualifies **ADR-0017 decision 5** by introducing a new projection that
selects the new facts; it does not widen the disclosure boundary.

It extends **ADR-0025**'s sitemap set to the published offering without
changing the one-origin rule, and it reuses **ADR-0032** decisions 3-5
unchanged.
