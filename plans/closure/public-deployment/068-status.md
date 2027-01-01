# Public Deployment Milestone 068 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/068-model-discovery-and-member-metadata-truthfulness-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-68--model-discovery-and-member-metadata-truthfulness-corrective`

Repository baseline reviewed: `4b00027fefdfda05f3046a51034232495e5a82c4` (branch `feat-auto-20261227-6c81a78f`).

Implementation commits or pull requests:

- None — the implementation is in the working tree on branch `feat-auto-20261227-6c81a78f` relative to `4b00027fefdfda05f3046a51034232495e5a82c4`; no commit, stage, or push was performed.

## 1. Executive finding

Milestone 068 is closed. The standard `/v1/models` response remains exactly the
four standard fields (`id`, `object`, `owned_by`, `name`) for authorized discovery,
and an exact-field-set test now pins that shape while the authenticated integration
profile keeps its rich metadata. The five documentation files that described
non-existent extension fields now match the response, and a tooling guard rejects
those false claims. The member `/my-account/models` page and the admin console branch
share one model-list entry builder over a bounded published-member projection: an
authorized model that is published while the public surface is mounted shows its
resolved public display name, its distinct identifier, and a percent-encoded link to
its public model page; a non-published authorized model shows only its identifier
with no link or public facts; a projection read failure falls back to identifier-only;
and a closed instance emits no dead link. The member surface stays script-free on its
existing palette, classes, assets, and CSP, and the projection reuses the existing
single-acquisition offering/catalog read with no per-model query and no benchmark
read. No schema, migration, new route, query, cache, configuration leaf, dependency,
palette, asset, or script changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Every authorized `/v1/models` item has exactly `id`, `object`, `owned_by`, and `name`; no extension field exists; authorization/discovery membership is unchanged; the authenticated integration profile still exposes its rich metadata under authentication | `rust/src/server/health.rs:14`, `rust/src/server/health.rs:58`, `rust/tests/model_discovery_api.rs` | pass | `model_discovery_api` passes and the exact-field-set assertion is part of the full serial suite (2,531 passed, 0 failed). |
| All five false documentation files are corrected and `docs/agent-configuration.md` remains truthful; the discovery-documentation guard passes and fails on a deliberate reintroduction of extension claims | `docs/api-reference.md`, `docs/thinking.md`, `docs/model-limits.md`, `docs/configuration.md`, `docs/providers.md`, `docs/agent-configuration.md`, `tests/tooling/test_model_discovery_documentation.py` | pass | The guard contributes 6 passing tests and the deliberate-revert proof is in section 4. |
| On `/my-account/models`, an authorized published model shows its published display name, the identifier when distinct, and a percent-encoded `/site/models/{id}` link only when the public surface is mounted; non-published authorized models are identifier-only; unauthorized models are absent; projection failure falls back to identifiers; empty states remain | `rust/src/server/member_surface.rs:455`, `rust/src/server/member_surface.rs:480`, `rust/src/server/member_surface.rs:501`, `rust/src/server/public_site.rs:1259`, `rust/tests/public_member_surface.rs`, `tests/tooling/test_public_site_member_surface.py` | pass | `public_member_surface` 27 passed; `test_public_site_member_surface.py` passes; the shared resolver is the M067 operator-aware display-name owner and the projection is bounded by authorized ids intersected with the published offering. |
| The admin console branch renders the same shared entries with visible identifiers and valid links only on mounted public surfaces; no dead link appears on a closed instance | `rust/src/server/member_surface.rs:480`, `rust/src/server/dashboard/admin.rs:1239`, `rust/tests/on_prem_admin_ui.rs` | pass | `on_prem_admin_ui` 29 passed; both branches call `model_entry_html` over the same `ModelEntry` values, and `published_member_models` returns `None` under a closed deployment profile. |
| The member surface stays script-free under its public CSP with existing palette/classes/assets; the bounded read uses one gate acquisition, fixed queries, no per-model query, and no benchmark read; `PUBLIC_PRESENTATION_REVISION` matches | `rust/src/server/public_site.rs:1259`, `rust/src/db/domains/public_read_models.rs:56`, `rust/src/public_site.rs:63`, `tests/tooling/test_public_page_validators.py` | pass | `published_member_models` reuses `published_page_inputs` with `PublishedRead::Directory` (no benchmark read); the presentation revision is `b9ad4a7b6c3e8751` and matches the validator digest. |
| Focused/full serial tests, both Clippy profiles, no-default check/clippy, tooling checks, deliberate-revert evidence, and doc validation pass | Section 4 | pass | All final commands exited 0; full suite 143 binaries/2,531 passed; tooling 1,044 passed (1 skipped). |
| No production `/v1/models` shape, schema/migration, route/query/cache/storage/config leaf, dependency, palette/asset/script change exists | `rust/src/server/health.rs:14`, `rust/assets/db/schema_manifest.json`, `rust/src/public_site.rs:63`, `rust/src/server/member_surface.rs` | pass | Schema head remains v91; no new config leaf or public stylesheet asset; no member script. |

## 3. Production implementation evidence

- `rust/src/server/health.rs:14` emits the standard four-field model list; the new
  exact-field-set test in `rust/tests/model_discovery_api.rs` asserts that shape and
  confirms the authenticated integration profile remains the separate rich projection
  at `rust/src/server/health.rs:58`.
- `rust/src/server/member_surface.rs:455` owns the shared `ModelEntry` builder
  `model_entries`; `:480` owns `model_entry_html`; `:501` renders `models_body`.
  `model_entries` keeps identifiers visible, adds a display name only when distinct
  and published, and attaches a path only when the projection returned one.
- `rust/src/server/public_site.rs:1259` adds `PublishedMemberModel` and the bounded
  `published_member_models` projection over the existing offering/catalog read with
  `PublishedRead::Directory`; it reuses the caller's generation lease and routing
  policy snapshot and returns `None` on a closed deployment profile or read failure so
  callers fall back to identifier-only entries. `percent_encode` is the existing
  encoder and builds the model path once.
- `rust/src/server/dashboard/admin.rs:1239` renders both the member and admin branches
  through the shared entries and `model_entry_html`.
- `docs/api-reference.md`, `docs/thinking.md`, `docs/model-limits.md`,
  `docs/configuration.md`, and `docs/providers.md` replace non-existent
  `eggpool.virtual`, `eggpool.capabilities`, `eggpool.limits`,
  `model_router`, and `eggpool.routing_priority` claims with the standard four-field
  response and the separate authenticated rich profile; `docs/agent-configuration.md`
  was checked and remains truthful.
- `rust/src/public_site.rs:63` carries the presentation revision
  `b9ad4a7b6c3e8751`, shared with the M067 public source-rendering update and matching
  the final digest.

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
- Focused targets from the final tree: `model_discovery_api` 1 passed;
  `public_member_surface` 27 passed; `on_prem_admin_ui` 29 passed; the
  `public_site` target passed within the full suite.
- Tooling: full `pytest tests/tooling/` 1,044 passed, 1 skipped in 144.05s; the new
  `test_model_discovery_documentation.py` contributes 6 passing tests;
  `test_public_site_member_surface.py` passes as extended; Ruff/pyright,
  `validate_release_docs.py` (7 docs, 0.9.0), and `git diff --check` pass.
- Deliberate-revert demonstration (captured during implementation): appending a
  legacy sentence claiming the non-existent `eggpool.capabilities` field was exposed
  on `/v1/models` to `docs/api-reference.md` made `test_model_discovery_documentation.py`
  fail (1 failed, 5 passed); restoring the file passed all 6 tests.
- The shared template edits also required re-locking
  `rust/assets/runtime-manifest.json` for `rust/config.example.toml` and
  `rust/config.sbc.example.toml`; `build_manifest` passed 4/4 and the rerun full suite
  passed. The M067 presentation update repinned `PUBLIC_PRESENTATION_REVISION`; the
  validator guard confirms the final `b9ad4a7b6c3e8751` digest.
- `cargo deny` was not run; no dependency or feature changed. No required command was
  skipped.

## 5. Invariant review

- `/v1/models` remains the standard authorized discovery response with exactly four
  fields; the authenticated integration profile remains the only rich projection.
- Publication is still not admission: the member projection intersects the member's
  authorized ids with the published offering and never changes admission, routing,
  health, or discovery membership.
- A display name or public link is emitted only for an authorized published model while
  the public model surface is mounted; an unpublished model reveals no public label,
  link, or facts.
- The member and admin branches share one entry builder and one bounded projection;
  the member surface stays server-rendered, script-free, and on its existing palette,
  classes, CSP, and assets.
- The public read keeps one gate acquisition, fixed queries, no per-model query, and no
  benchmark read on the directory/sitemap path.

## 6. Failure and recovery review

- A projection read failure or missing projection yields `None`, and callers render
  identifier-only entries with no link; the page remains usable.
- A closed deployment profile yields no projection and therefore no dead model links;
  the admin branch keeps identifiers visible.
- An empty authorized set returns an empty projection and preserves the existing
  empty-state paragraph and explanation branches.
- Escaping is applied once to identifiers and display names; an identifier with path or
  query-reserved bytes is percent-encoded once in the model path.
- Unauthorized models never enter the projection or the rendered list.

## 7. Migration and compatibility review

- No schema, migration, storage, cache, query parameter, or configuration leaf was
  added; the existing bounded offering/catalog read and listing APIs are reused.
- No production `/v1/models` shape or authorization behavior changed; the frozen JSON
  response is pinned by the new exact-field test.
- The member surface keeps its existing shell, classes, CSP, and asset set; only the
  code-owned presentation revision moved for the final hashed sources and the digest
  matches.
- Documentation changes are prose-only and describe the standard discovery shape and
  the authenticated rich profile that already existed; rollback is a source/doc revert
  with no data migration.

## 8. Security review

- The member list introduces no new authority or caller-controlled input; it reads the
  member's existing authorized ids and the operator's published offering.
- A model outside the member's authorized set or outside the published offering is
  never disclosed; a model published but not authorized stays absent, and an
  authorized but unpublished model reveals only its own identifier.
- Public links are emitted only when both the model is published and the public model
  surface is mounted, so the member surface never carries a dead or unauthorized link.
- Identifiers, labels, and labels from operator data are escaped once; the member page
  remains script-free under the public CSP.
- No credential, session cookie, secret, or raw upstream data appears in the member
  list, tests, or docs.

## 9. Documentation and operations

- Corrected discovery docs: `docs/api-reference.md`, `docs/thinking.md`,
  `docs/model-limits.md`, `docs/configuration.md`, and `docs/providers.md`;
  `docs/agent-configuration.md` checked and left truthful.
- `architecture/deep-dive-dashboard.md` records the shared member/admin model-list
  entries, the bounded published-member projection, no-benchmark read, and the
  mounted-surface link rule.
- New guard: `tests/tooling/test_model_discovery_documentation.py` (6 tests) rejects
  the non-existent extension claims and stale old verification phrasing; the existing
  member-surface guard extends to the new entries.
- The closure record, implementation plan header, roadmap section 12 row/body, and
  registry are updated in this same change set.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | An authorized model that the operator has not published intentionally shows identifier-only with no public link. | A member can call the model but sees no public page link until the operator publishes it. | Intended by ADR-0036/ADR-0033; no action for M068. |
| low | A projection read failure falls back to identifier-only entries. | A transient read failure hides display labels and links for that request without blocking the list. | Intended fail-safe fallback, covered by tests; no action for M068. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 068 is closed. The standard discovery-shape test, corrected discovery
documentation, shared member/admin model-list entries, bounded published-member
projection, and script-free member presentation are implemented and verified against
the acceptance criteria. Correctives M066, M067, and M069 are closed through their own
records; the public-deployment roadmap remains active for M010 (conditionally closed)
and M008 (blocked).

## 12. Registry updates

`plans/registry.md`, the public-deployment roadmap, the implementation plan, and
this record are updated in the same change set: the dependency-ready Public
deployment M068 row reads `implemented` with a closed-through note; the plan header
reads `Status: implemented`; the roadmap section 12 row reads `closed` with this
record and a dash blocker; the roadmap body states the closure; the registry's active
public-deployment roadmap row records M066–M069 as closed; and the recently-closed
table gains the Public deployment M068 row. No historical closure record is
rewritten.
