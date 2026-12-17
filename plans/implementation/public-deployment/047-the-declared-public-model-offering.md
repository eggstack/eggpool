# Public Deployment Milestone 047 — The declared public model offering

Status: implemented

Repository baseline: `526bc67d`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-47--the-declared-public-model-offering`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md`
  (accepted; decisions 1-4 are the contract this milestone implements)
- None other is required: this milestone adds no disclosure family, no
  authorization rule, and no routing behaviour.

Primary class: capability

## 1. Objective

Let the operator declare, once and durably, which of the models this instance
serves are published to visitors, and expose that declaration as one bounded
projection the public surface can read.

The milestone delivers the declaration, its bound, its console editor, its CLI
read, and the projection. It does not render the directory or a model page;
M049 does that, and M048 supplies the facts those pages show.

## 2. Why this milestone is ready

ADR-0036 is accepted and is this milestone's only hard dependency. The stored
publication pattern it follows is already in the repository: a console-edited
public state singleton and a console-edited public row table, each with its
own additive migration, its own administrator-fenced mutation, and a renderer
that reads the stored row rather than a configuration leaf. The servable fact
it intersects with already exists in the routing policy and is already
projected by the coordinator.

M042 is soft: its per-model page family stays mounted and keeps its bounded
segment rule, and only the set that populates it changes when M049 lands. No
other registered milestone declares M047.

## 3. Current implementation evidence

- `rust/src/catalog/cache.rs::ModelCatalogCache::exposed_model_ids` returns
  every catalog model id except `__deprecated__`. It is the projection
  `catalog_model_ids` serves, and it is not the set the instance can serve.
- `rust/src/routing_policy.rs::RoutingPolicySnapshot::model_enabled` answers
  the durable per-provider-model enable fact, with absence inheriting `true`.
  `revision` and `model_policy_rows` expose the snapshot's identity and its
  rows for the admin surface.
- `rust/src/coordinator/endpoints.rs::qualified_model_ids` is the one place
  that collapses the catalog's provider-model keys, the known-provider set,
  the enable policy, and an optional authorization snapshot into qualified
  ids. It returns `model/provider` strings and is consumed by the
  separate-exposure discovery branch.
- `rust/src/coordinator/endpoints.rs::discovery_model_ids_with` and
  `authorized_discovery_model_ids_with` are the discovery projections. They
  are not this milestone's consumer and are unchanged by it.
- `rust/src/server/public_site.rs::current_catalog_model_ids` and
  `published_week_models` are how the public model pages decide eligibility
  today: catalog existence intersected with the trailing-week leaderboard,
  bounded by `PUBLIC_WEEK_SERIES_MODEL_LIMIT`.
- The stored-publication pattern: `public_site_state` (migration v79) with
  `rust/src/public_site_content.rs`, and `public_site_markdown_pages`
  (migration v82) with the console editor route group in
  `rust/src/server/mod.rs`. Both are read by the public handlers and written
  only through an administrator-fenced, CSRF-checked, audited console action.
- The console already mounts `/routing/policy` with
  `dashboard::routing_policy_page` and `set_routing_model_policy`, so the
  per-model enable fact has an operator surface. That surface decides
  routing, not publication.
- The model-info CLI (`rust/src/cli.rs::ModelInfoCommand`,
  `rust/src/runtime.rs::modelinfo`, `rust/src/operations/operator.rs`) is
  the read-only operator-command shape a listing command follows.

## 4. Invariants that must not regress

- Publication is not admission. No admission, authorization, routing,
  discovery, quota, or health path reads the offering, and a model omitted
  from it stays callable by every user entitled to it.
- The published set is never derived from traffic, from the catalog, or from
  discovery; an empty declaration publishes nothing.
- The published set never claims a model the instance cannot serve.
- `/v1/models` keeps its authorized-discovery projection and its response
  shape.
- The offering is bounded by a code-owned constant, and the bound is enforced
  at write time, not only at render time.
- The declaration is durable and ordered; the operator's order is the order a
  reader sees.
- No credential, secret, account, provider, or member fact enters the table,
  the CLI output, or a diagnostic.
- An unreadable or unavailable store fails the public surface closed rather
  than falling back to the catalog.

## 5. Scope

### In scope

- One additive migration creating the offering table.
- One module owning the declaration, its bound, its validation, its read, its
  write, and the published-set projection.
- One servable-projection accessor on the inference handle, owned by the
  routing side, returning the de-duplicated model ids that have at least one
  enabled provider-model pair under the effective policy snapshot.
- A console editor: the servable models with their current publication state,
  add and remove, an operator-order control, the published set with any
  declared-but-unservable disagreement, and a bounded "add every currently
  served model" bootstrap.
- A read-only CLI listing the declaration and the published set.
- Tests and a guard for the non-derivation rule.

### Explicitly out of scope

- The directory page and the per-model pages (M049).
- Model facts, their provenance, and their rendering (M048).
- The comparison pair selector (M050).
- Any admission, authorization, routing, discovery, quota, or health change,
  and any change to `/v1/models`.
- Any configuration leaf. The offering is stored operator state, not
  configuration.
- Any external metadata or benchmark supply (M051).

## 6. Required production changes

**Storage.** One additive migration creates a table keyed by model id with an
explicit position column and a created timestamp, and a foreign key to
`models` that cascades on delete. The table carries no singleton: absent rows
are "nothing is published", which is distinct from a declared-empty list only
in the operator's console, not in the database.

**Ownership.** One module owns the declaration and the projection. It validates
a candidate id against the catalog, enforces the bound, writes the row and its
operator audit entry in one transaction, and answers two reads: the declared
list, and the published list (declared intersected with servable, order
preserved). It does not re-implement serving.

**The servable projection.** The routing side gains one accessor beside
`qualified_model_ids` that answers the distinct model ids with at least one
enabled pair, from the same provider-model keys and the same snapshot
`qualified_model_ids` reads. The public module calls it; it never inspects
`provider_model_policy` itself and never uses `catalog_model_ids` as a
substitute.

**Operator surface.** A console page under the existing dashboard route group
lists the servable models with a checkbox or add/remove control, shows the
published set in order, names each declared-but-unservable model, and offers
the bootstrap action. Mutation goes through the existing
`with_browser_admin_session` fence, the existing CSRF rule, and the existing
audit path. The page states that publication does not grant access.

**CLI.** One read-only command lists the declared and published sets, with the
disagreement count. It follows the bounded, secret-free shape of the
model-info listing and adds no mutation path.

**Failure semantics.** Every read returns a typed error rather than an empty
list when the store is unavailable, so the callers can fail closed. A write
against an id the catalog does not know is refused; an id the catalog later
withdraws is filtered at read and reported to the operator, never silently
deleted.

**Guards.** A tooling guard pins the non-derivation rule in the source: the
public module must not call `catalog_model_ids` for eligibility, and the
bound constant must be the only ceiling.

## 7. Ordered work packages

### Work package A — The store and the projection

Intent: the declaration exists, is bounded, and is readable as two sets.

Required changes: the migration; the module with `declared`, `published`,
`add`, `remove`, `set_order`, and the bound; catalog validation at write;
typed errors.

Acceptance evidence: unit tests for the bound, the order, the empty
declaration, the declared-but-unserved omission, the undeclared-but-served
exclusion, and the unreadable-store error; a migration test that the table is
additive and the foreign key cascades.

### Work package B — The servable accessor

Intent: one served projection, owned by routing, consumed by publication.

Required changes: one accessor on the inference handle beside
`qualified_model_ids`; no change to selection, discovery, or admission.

Acceptance evidence: a test that the accessor returns the de-duplicated ids of
the enabled pairs, that a model with every pair disabled is absent, and that
`discovery_model_ids_with` and `/v1/models` are unchanged across the change.

### Work package C — The console editor

Intent: the operator can declare, order, and inspect the offering.

Required changes: the page, the mutation handlers, the bootstrap action, the
disagreement display, the audit entry.

Acceptance evidence: an administrator-fenced test that a non-administrator is
refused, a CSRF test, an audit-row test, and a page test that the published
set and the disagreement are shown in the operator's order.

### Work package D — The read-only CLI

Intent: an operator can read the declaration without a browser.

Required changes: the command variant, its runtime adapter, its bounded read.

Acceptance evidence: a test of the human and JSON shapes, an empty-declaration
message, and a secret-free assertion over the output.

### Work package E — The guard and the documentation

Intent: the rule that publication is not derivation cannot silently regress.

Required changes: the tooling guard, the deployment-guide paragraph, the
changelog entry, and the console copy that states publication is not access.

Acceptance evidence: the guard fails against a deliberately substituted
`catalog_model_ids` call and a raised bound; the documents describe the
stored declaration and the upgrade step.

## 8. Failure, cancellation, restart, contention semantics

- A write is one transaction with its audit row; a failure leaves neither.
- Two concurrent writes serialize on the database gate; the later one sees the
  earlier row, so the bound cannot be exceeded by a race.
- A catalog refresh that adds or withdraws a model does not rewrite the
  declaration. The published read recomputes the intersection on every call,
  so a withdrawn model disappears from publication and returns if it
  reappears, with the operator's row intact.
- A generation reload does not clear the declaration: it is durable state, not
  generation state.
- A read during a write sees either the previous or the next set, never a
  partial one.
- The bootstrap action is bounded and idempotent: running it twice adds
  nothing new.

## 9. Compatibility and migration

The migration is additive and seeds no row. An upgraded instance publishes
nothing until the operator declares the offering; the console bootstrap makes
that one action, and the deployment guide and changelog state it. The existing
`/site/models/<id>` and `/site/models/compare` routes keep their shapes and
their bounded segment rule; M049 changes the set that populates them. No
configuration leaf is added, so no reload classification changes.

## 10. Required tests

- `rust/tests/public_offering.rs` (new target): store, bound, order,
  intersection, empty declaration, unreadable store, cascade.
- `rust/tests/public_site_models.rs`: proof that the public surface's
  eligibility helper is not wired to `catalog_model_ids` for the offering,
  and that the routes still mount under an operator-public profile only.
- `rust/tests/operations_o007.rs` or a sibling: the CLI read shape.
- `rust/tests/model_policy.rs` and `rust/tests/routing_policy.rs`: the
  servable accessor and the unchanged discovery projections.
- Dashboard tests: the editor's admin fence, CSRF, audit, and rendering.
- A tooling test under `tests/tooling/` for the non-derivation guard.

Serial: `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_offering -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- `docs/deployment.md`: the public-site section states the offering, the
  upgrade step, the bootstrap, and that publication is not access.
- `CHANGELOG.md`: one entry for the stored declaration and its console
  surface.
- `AGENTS.md`: the public-site bullet gains the rule that publication is an
  operator declaration, never a derivation from the catalog or traffic.
- `plans/registry.md` and the roadmap's status table: the registration.

## 13. Acceptance criteria

- An operator can declare an ordered set of served models from the console,
  and the same set is readable from the CLI.
- The published set equals the declaration intersected with the servable
  projection; an empty declaration publishes nothing; a declared model with
  every pair disabled is omitted and reported; an undeclared served model is
  not published.
- The bound refuses the over-limit write with a typed error.
- `/v1/models`, discovery, admission, routing, and health are unchanged, and a
  model omitted from the offering remains callable.
- The public surface cannot fall back to the catalog when the store is
  unreadable.
- The mutation is administrator-fenced, CSRF-checked, and audited.

## 14. Stop conditions

Stop and report rather than improvise when:

- the servable projection cannot be expressed without changing selection,
  discovery, or admission semantics;
- a second durable definition of "served" is proposed beside the routing
  policy;
- the write path would require an authorization change;
- the milestone is asked to make publication authoritative for access;
- the store cannot be read on the public path without widening the read
  budget or the cache identity beyond this milestone's scope.

## 15. Closure evidence required

- The migration and the table, with the cascade proven.
- The published-set tests, including the empty and disagreement cases.
- The bound refusal, the order round-trip, and the audit row.
- The unchanged-discovery evidence: `/v1/models` and
  `discovery_model_ids_with` tested identical before and after.
- The console fence, CSRF, and audit evidence.
- The CLI read shape and its secret-free assertion.
- The guard failing against a deliberate violation.
- The full serial suite, both Clippy shapes, the no-default-features check,
  and the tooling suite.

## 16. Handoff notes

- Ruff and pyright cover `scripts/` and `tests/tooling/`; the guard is a
  Python test there.
- Rust tests are serial; never run the tooling suite beside a cargo build.
- The dashboard editor follows the existing public-site editor pattern; do not
  introduce a second fence, a second audit path, or a second CSRF rule.
- Do not touch `provider_model_policy` semantics: this milestone reads the
  snapshot, and the routing owner keeps the write surface.
- The bound is code-owned. A configuration leaf for it would make the public
  route family's ceiling operator-variable and is out of scope.
