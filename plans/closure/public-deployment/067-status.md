# Public Deployment Milestone 067 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/067-operator-model-fact-publication-and-provenance-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-67--operator-model-fact-publication-and-provenance-corrective`

Repository baseline reviewed: `4b00027fefdfda05f3046a51034232495e5a82c4` (branch `feat-auto-20261227-6c81a78f`).

Implementation commits or pull requests:

- None — the implementation is in the working tree on branch `feat-auto-20261227-6c81a78f` relative to `4b00027fefdfda05f3046a51034232495e5a82c4`; no commit, stage, or push was performed.

## 1. Executive finding

Milestone 067 is closed. One shared resolver now gives every public model label a
single operator-aware precedence — routing-policy metadata overlay, stored
`model_info_overrides.display_name`, configured `[model_info.overrides].display_name`,
then the catalog name — with blank values ignored, operator tiers carrying the
existing `OperatorDeclaration` class, catalog names carrying `UpstreamCatalog`, and
only published models reflecting an operator name. The directory, model page title
and crumbs, comparison labels, statistics labels, and pricing labels read that
resolved name while selector values and series matching keep raw identifiers. Every
non-empty `Fact.source` now renders visibly and escaped beside the existing fact
definition; the nine fact keys, five classes, and definitions are unchanged and the
presentation revision digest matches. Effective limit provenance is truthful through
catalog parsing, deterministic provider-minimum merging, operator overrides, and
public mapping. The console facts form is reachable, prefilled, and truthfully
copied for a known catalog model without a canonical row while the admin/CSRF,
unknown-model, read-only, and audit boundaries remain. No schema, migration, new
public fact key/class, route, query, palette colour, asset, or script was added.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A stored or configured operator display name appears on every public label for a published model under overlay > stored override > configured override > catalog precedence, with `OperatorDeclaration` class, blanks ignored, catalog `UpstreamCatalog`, and unpublished identifiers not reflected | `rust/src/public_model_facts.rs:170`, `rust/src/server/public_site.rs:1009`, `rust/tests/public_model_facts.rs`, `rust/tests/public_site_models.rs`, `rust/tests/public_site_model_pages.rs`, `rust/tests/public_site_stats_leaderboard.rs` | pass | `public_model_facts` 13 passed; `public_site_models` 36 passed; `public_site_model_pages` 2 passed; `public_site_stats_leaderboard` 6 passed; tests cover all four tiers, blanks, classes, and non-reflection for unpublished identifiers. |
| Every fact with a non-empty `Fact.source` displays that source visibly and escaped in the public fact sheet; the nine fact definitions, five classes, and presentation digest stay unchanged | `rust/src/server/public_site.rs:3196`, `rust/src/public_site.rs:63`, `tests/tooling/test_model_fact_publication.py`, `tests/tooling/test_public_model_fact_definitions.py`, `tests/tooling/test_public_page_validators.py` | pass | Source renders once through `html_escape` in the existing quiet `.site-note` typography inside the Meaning cell; `PUBLIC_PRESENTATION_REVISION` is `b9ad4a7b6c3e8751` and matches the tooling digest; deliberate-revert proof is in section 4. |
| Effective context/input/output limits publish the correct source after catalog parsing, deterministic minimum merge, and overrides; multi-provider ties are deterministic; no parsed value is falsely unknown and no merged value is blanket conservative; operator overrides read operator | `rust/src/catalog/cache.rs:1043`, `rust/src/catalog/cache.rs:1409`, `rust/src/catalog/cache.rs:1429`, `rust/src/public_model_facts.rs:474`, `rust/tests/catalog_refresh.rs`, `rust/tests/public_model_facts.rs` | pass | `catalog_refresh` 10 passed; `parse_limits` records `upstream_metadata`/`unknown`, `get_effective_limits` sorts by provider id before selecting the minimum source, `apply_overrides` marks `provider_override`/`global_override`, and `limit_source` maps operator/catalog/unknown correctly. |
| An administrator can open the console facts form for an existing catalog model without a canonical row, see truthful prefill, and save changes that reach the public page; read-only dashboards show no form; unknown models are refused; admin/CSRF fences, blank-unchanged behavior, and audit remain | `rust/src/server/dashboard/routes.rs:106`, `rust/src/server/dashboard/routes.rs:133`, `rust/src/server/dashboard/routes.rs:165`, `rust/src/server/dashboard/render/models.rs:329`, `rust/src/server/dashboard/render/models.rs:356`, `rust/src/server/dashboard/render/models.rs:387`, `rust/src/db/domains/operator.rs:415`, `rust/tests/on_prem_admin_ui.rs`, `rust/tests/dashboard_public_model_page.rs` | pass | `on_prem_admin_ui` 29 passed; `dashboard_public_model_page` 3 passed; the draft reads only stored override columns (`family`, `display_name`, `notes`), never synthesizes catalog values, and the form copy states all required public/metadata, blank, hiding/retention/republish, unknown, and publication-not-access facts. |
| The nine fact definitions/five classes, offering bound, one-acquisition fixed-query public read, directory/sitemap no-benchmark read, M060 validator/304 behavior, and `/v1/models` stay unchanged | `rust/src/public_model_facts.rs:81`, `rust/src/db/domains/public_read_models.rs:56`, `rust/src/db/domains/public_read_models.rs:127`, `tests/tooling/test_model_fact_publication.py`, `rust/src/server/health.rs:14` | pass | The stored display-name lookup is one parameterized query keyed by the offering's published ids inside the existing `sql_call`; directory/sitemap still skip the benchmark read; `/v1/models` still emits only the standard four fields. |
| Focused and full serial tests, strict Clippy in both profiles, no-default check/clippy, Ruff/pyright/tooling pytest, deliberate-revert evidence, and release-doc validation pass | Section 4 | pass | All final commands exited 0; full suite 143 binaries/2,531 passed; tooling 1,044 passed (1 skipped). |
| No new public fact key, class, definition, schema/migration, route, query, config leaf, palette colour, asset, script, or external fetch exists | `rust/src/public_model_facts.rs:81`, `rust/assets/db/schema_manifest.json`, `rust/src/public_site.rs:63`, `rust/src/server/public_site.rs` | pass | Schema head remains v91; the fact guard pins the nine keys/five classes; no public CSS/asset/script file changed. |

## 3. Production implementation evidence

- `rust/src/public_model_facts.rs:170` owns `resolve_display_name`; the extended
  `ModelFactInput` carries catalog, stored override, configured override, and overlay
  inputs; `model_facts` and `model_fact_line` both call the shared resolver and map
  operator tiers to `OperatorDeclaration` and the catalog tier to `UpstreamCatalog`.
  `rust/src/public_model_facts.rs:474` maps limit-source tokens to operator, catalog,
  or unknown.
- `rust/src/db/domains/public_read_models.rs:56` keeps the single acquisition and
  extends it with the bounded stored display-name read
  (`read_stored_display_names_on_connection`, `:127`); the directory/sitemap branch
  still returns no benchmark rows.
- `rust/src/server/public_site.rs:1009` builds configured operator names bounded by
  the published offering; `PublishedModels` carries stored and configured maps;
  directory, model page title/crumbs, comparison selectors/headers/facts/benchmarks,
  statistics labels, and pricing labels use the resolved name;
  `rust/src/server/public_site.rs:3196` renders the escaped `Fact.source` in the fact
  sheet; the validator folds `fact.source`, `comparison.option_label`,
  `comparison.model_label`, and `comparison.benchmark_model`.
- `rust/src/catalog/cache.rs:1429` sets `upstream_metadata` or `unknown` in
  `parse_limits`; `rust/src/catalog/cache.rs:1043` sorts provider rows by provider id
  and calls `merged_limit_minimum` (`:1409`) for context/input/output; override
  application sets `provider_override`/`global_override`.
- `rust/src/server/dashboard/routes.rs:106` gates the facts form for an existing
  catalog model without a canonical row through `catalog_model_exists`; `:133`
  builds canonical drafts; `:165` reads override-only facts for a catalog model with
  no canonical row. `rust/src/server/dashboard/render/models.rs:387` renders the
  truthful copy and form; `rust/src/db/domains/operator.rs:415` owns the bounded
  override-column read.
- `rust/src/public_site.rs:63` carries the repinned presentation revision
  `b9ad4a7b6c3e8751`.
- `architecture/deep-dive-dashboard.md`, `architecture/deep-dive-model-info.md`,
  `docs/deployment.md`, `rust/config.example.toml`, and `AGENTS.md` state the single
  display-name precedence, visible source provenance, limit-source truthfulness, and
  console form behavior without changing the nine keys/five classes.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-test-state.XXXX); XDG_STATE_HOME="$TMPH/state" EGGPOOL_RUNTIME_DIR="$TMPH/runtime" cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- Formatting, strict default Clippy, no-default check, and strict no-default Clippy:
  exit 0.
- Full isolated serial workspace suite: 143 binaries reported `test result: ok`;
  2,531 passed, 0 failed, 72 ignored; exit 0.
- Focused targets from the final tree: `public_model_facts` 13 passed;
  `catalog_refresh` 10 passed; `public_site_models` 36 passed;
  `public_site_model_pages` 2 passed; `public_site_benchmarks` 4 passed;
  `public_site_stats_leaderboard` 6 passed; `dashboard_public_model_page` 3 passed;
  `on_prem_admin_ui` 29 passed; `public_member_surface` 27 passed.
- Tooling: full `pytest tests/tooling/` 1,044 passed, 1 skipped in 144.05s; the new
  `test_model_fact_publication.py` contributes 7 passing tests; Ruff format/check,
  pyright, `validate_release_docs.py` (7 documents, 0.9.0), and `git diff --check`
  all pass.
- Deliberate-revert demonstration: changing `html_escape(source)` to `source` in
  the fact-sheet source rendering made `pytest tests/tooling/test_model_fact_publication.py
  -k source` fail (1 failed, 1 passed, 5 deselected) at the source-escaping assertion.
  The line was restored with an identical SHA-256
  (`a45910657f7735510cc6a07d210f770d917cf69105be204a4e566ab0c48d55cd`), and the guard
  plus validators passed 18 tests.
- Corrective verification findings fixed before closure: the M067 implementation pass
  reported a workspace Clippy `type_complexity` tuple annotation in
  `rust/tests/model_info_lifecycle.rs` and a retired-key comma-count assertion in
  `rust/src/runtime.rs`; the tuple was replaced with `CanonicalRowColumns` and the
  assertion now checks one line plus one occurrence per key. The full Rust suite then
  passed 143 binaries/2,531 tests. The shared configuration-template edits required
  re-locking `rust/assets/runtime-manifest.json` for `rust/config.example.toml` and
  `rust/config.sbc.example.toml`; `build_manifest` passed 4/4 after the re-lock.
- `cargo deny` was not run; no dependency or feature changed. No required command was
  skipped.

## 5. Invariant review

- `resolve_display_name` is the single precedence owner; both public projections call
  it and no duplicate precedence was added.
- Operator names are reflected only for published models; unpublished identifiers keep
  the uniform not-found behavior and never expose an operator name or page.
- The nine fact keys, five classes, and definitions are pinned unchanged by
  `test_public_model_fact_definitions.py` and `test_model_fact_publication.py`; the
  source is rendered in the existing Meaning cell with no new column, class, palette
  colour, script, or asset.
- The public read stays one gate acquisition with fixed queries and no per-model query;
  directory and sitemap still perform no benchmark read.
- The public/member surfaces remain script-free under the existing CSP, and the
  presentation revision digest matches the final hashed sources.

## 6. Failure and recovery review

- A stored display-name read failure yields no stored names and falls back to the
  configured override, catalog name, or identifier; it never fails the public page.
- A canonical-row read failure or a missing canonical row offers the override-only
  draft for a known catalog model; an unknown model is refused without writing.
- The facts form keeps the CSRF-first administrator fence and existing audited POST;
  a read-only/public dashboard renders no operator form.
- Operator overrides and hidden-benchmark state survive model-info merges; hiding
  retains all stored benchmark rows and republishing restores them.
- Validator folding of the source and resolved labels invalidates cached public HTML
  when those values change; the stored-input 304 path remains unchanged.

## 7. Migration and compatibility review

- No schema, migration, or stored-row rewrite landed; the existing
  `model_info_overrides`, `model_info_canonical`, and benchmark tables are read as
  they already are. Schema head remains v91.
- The new configured display-name source uses the existing
  `[model_info.overrides]` configuration leaf; no new leaf or default was added.
  Blank or whitespace-only values are treated as absent across all tiers.
- Limit-source bookkeeping changed from hardcoded unknown/conservative to truthful
  supplier names; old rows with no recorded source read `unknown` rather than an
  invented value. No data migration or compatibility shim is needed.
- No public route, query parameter, fact key, class, definition, palette, asset, or
  script changed; rollback is a source revert with no data migration to undo.

## 8. Security review

- Source values are untrusted text and are escaped once before markup; fact values,
  labels, identifiers, and form fields remain escaped through the existing helpers.
- The stored display-name read is one parameterized query bounded by the published
  offering ids, inside the existing database acquisition; no SQL escaped the database
  boundary and no per-model query was added.
- The console facts form keeps the administrator and CSRF fences, refuses unknown
  models without writing, and records the existing audited actions; a read-only
  dashboard shows no form.
- Publication still grants no access: admission, authorization, routing, discovery,
  and health behavior are unchanged, and unpublished identifiers are not reflected.
- No secret, credential, session token, prompt, or raw body appears in tests, docs, or
  the stored display-name read.

## 9. Documentation and operations

- `architecture/deep-dive-dashboard.md` documents the console facts form,
  display-name precedence, visible fact provenance, and single-acquisition stored-name
  read; `architecture/deep-dive-model-info.md` documents the same precedence and limit
  provenance in the model-info deep dive.
- `docs/deployment.md` states the four-tier label precedence, visible escaped source
  provenance, effective limit provenance, all-source hide with retained/republishable
  rows, publication-not-access, and the reachable console form; `AGENTS.md` and
  `rust/config.example.toml` carry the same operator-facing conventions.
- `tests/tooling/test_model_fact_publication.py` (7 tests) pins the nine definitions,
  five classes, shared precedence, bounded read, escaped source rendering, limit
  provenance, and truthful form copy; `test_public_page_validators.py` confirms the
  updated digest.
- The closure record, implementation plan header, roadmap section 12 row/body, and
  registry are updated in this same change set; M066's lifecycle paragraphs and
  M069's CLI block remain intact.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The comparison fact table renders no `Fact.source`; each model's own fact sheet renders every non-empty source. | A reader comparing two models sees sources on each model page rather than repeated in the side-by-side table. | None for M067; the single fact-sheet source requirement is met and the boundary is documented in `architecture/deep-dive-dashboard.md`. |
| low | For a known catalog model with no canonical row, the facts form prefills only stored override columns and leaves license blank rather than synthesizing catalog values. | The form never presents catalog data as operator input. | Intended behavior; the operator supplies values explicitly and sees the truthful note. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 067 is closed. Public label precedence, fact-source visibility, effective
limit provenance, and the console form reachability/truthfulness corrections are
implemented and verified against the acceptance criteria. Correctives M066, M068,
and M069 are closed through their own records; the public-deployment roadmap remains
active for M010 (conditionally closed) and M008 (blocked).

## 12. Registry updates

`plans/registry.md`, the public-deployment roadmap, the implementation plan, and
this record are updated in the same change set: the dependency-ready Public
deployment M067 row reads `implemented` with a closed-through note; the plan header
reads `Status: implemented`; the roadmap section 12 row reads `closed` with this
record and a dash blocker; the roadmap body states the closure; the registry's active
public-deployment roadmap row records M066–M069 as closed; and the recently-closed
table gains the Public deployment M067 row. No historical closure record is
rewritten.
