# Public Deployment Milestone 064 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/064-public-statistics-model-label-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-64--public-statistics-model-label-corrective`

Repository baseline reviewed: `6c385b86` (branch `feat-auto-20261217-281a7a49`).

Implementation commits or pull requests:

- `922c5fd6` — registered Public deployment M064 as the corrective for the statistics chart's raw-identifier labels.
- `0ec511a4` — threads `published: Option<&PublishedModels>` into `render_period_traffic` and its chart helpers, applies `published_model_label` to the aligned-table headers, legend names, tooltip breakdown lines, and bucket spoken description, recomputes `PUBLIC_PRESENTATION_REVISION`, adds the focused statistics label fixture, and updates the dashboard architecture display-name bullet.

## 1. Executive finding

Milestone 064 is closed. Public deployment M061's display-name rule covered the
directory, model page, comparison page, statistics leaderboard, and pricing
rates, but the statistics daily-traffic chart still emitted the raw identifier
in its aligned-table column headers, legend names, tooltip breakdown lines, and
bucket aria-label descriptions. The statistics page therefore printed
`northstar-sonnet` while the leaderboard on the same page printed
`Northstar Sonnet`.

`render_stats_sections` now passes the already-loaded published offering into
`render_period_traffic`, and the aligned-table header, legend, tooltip
breakdown, and spoken-description renderers call the existing
`published_model_label` resolver. Model-id matching, series keys,
`bucket_model_value`, segment indexes, and the published offering set are
unchanged. A published identifier with a display name renders that name; a
published identifier without one and a non-published identifier render the
identifier, and a non-published identifier's catalog display name is never
exposed. No figure, window, methodology sentence, chart geometry, route, query,
stylesheet byte, palette colour, asset, migration, or stored value changed.
`PUBLIC_PRESENTATION_REVISION` moved so an eligible public HTML validator
changes on the next request while the stored-input `304` path stays intact.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The daily-chart aligned-table column headers, legend names, tooltip lines, and bucket aria-label descriptions read the display name for a published model and the identifier otherwise | rust/src/server/public_site.rs:4667, rust/src/server/public_site.rs:4826, rust/src/server/public_site.rs:4993, rust/tests/public_site_models.rs:1146-1177 | pass | The focused fixture publishes `Northstar Sonnet` with a display name, publishes `model-b` with none, and leaves `m064-unlisted` non-published with `Hidden Label`; the four aligned headers and four legends read `Northstar Sonnet`, `model-b`, and `m064-unlisted`, the tooltip and spoken description match, and `Hidden Label` never appears. |
| A display name resolves only for an identifier in the current published offering | rust/src/server/public_site.rs:980-985, rust/src/server/public_site.rs:3978, rust/tests/public_site_models.rs:1173-1177 | pass | `published_model_label` returns `models.display_name(model_id)` only when the offering holds the identifier, else the identifier. |
| Every published figure, caption, window, methodology sentence, chart geometry, series order, segment class, and disclosure boundary is unchanged; every figure remains text in the aligned table | rust/src/server/public_site.rs:4294, rust/src/server/public_site.rs:4826, rust/src/server/public_site.rs:4993 | pass | Only display strings changed; matching stays on model ids, segment classes and series order stay, and `group_digits(value)` still renders the aligned-table figure. |
| `PUBLIC_PRESENTATION_REVISION` matches the tooling digest; an unchanged revision with unchanged inputs still answers 304; a code-only presentation change turns a matching request into a whole 200; M060's acquisition counts, excluded-handler matrix, and security headers are unchanged | rust/src/public_site.rs:63, tests/tooling/test_public_page_validators.py:82, rust/src/server/public_site.rs:1502-1510, rust/src/server/public_site.rs:5683, rust/tests/public_site.rs:2492 | pass | The revision guard recomputes the digest over the three normalized presentation sources; the unit test pins that a changed revision changes the validator; the public-site tests cover fresh validators, weak/list/wildcard matching, and the no-validator eligible-surface matrix. |
| The public palette digest, 52-variable vocabulary, stylesheet bytes, asset manifest, script-free policy, routes, queries, and stored data are unchanged | rust/src/theme.rs:2128, rust/tests/public_site_models.rs:1100 | pass | The implementation commit changes no `SITE_CSS` rule, palette, asset, route, query, schema, or stored value; the focused public and tooling guards pass. |
| Focused statistics tests and the public-surface tooling guards pass | rust/tests/public_site_models.rs:1100 | pass | `public_site` 74, `public_site_models` 26, `public_site_model_pages` 1, `public_site_stats_leaderboard` 5, `..._window` 5, `..._period` 9, `..._interaction` 9, `public_site_benchmarks` 3, `public_site_content` 17, `public_site_markdown_pages` 12, `public_member_surface` 19, and `public_registration` 17 passed; the public/member tooling group passed 101 tests. |
| Browser measurement at 390x844 and 1280x800 records zero page overflow and the resolved labels on `/site/stats?period=30d` | rust/src/server/public_site.rs:4667 | pass | Both viewports report `o=0`, `s=0`; the aligned header reads `Day | Northstar Opus | Northstar Haiku | Northstar Sonnet | Total` in four tables; display names appear 122/123 times while raw identifiers remain once each in matching keys; 30-row aligned tables keep the sticky first column. |
| The full default/no-default check, strict Clippy in both profiles, the serial workspace suite, the tooling suite, and release-document validation pass | rust/tests/public_site.rs:2492 | pass | Commands and results are in section 4; the serial workspace run reported 137 test binaries and 2,199 passed tests with 0 failed. |

## 3. Production implementation evidence

- `rust/src/server/public_site.rs:3978` passes `published` into
  `render_period_traffic(stats, published)`. The function signature at
  `rust/src/server/public_site.rs:4294` now receives
  `published: Option<&PublishedModels>` and forwards it to
  `build_stats_chart`, the legend renderer, and the aligned-table renderer.
- The aligned-table header at `rust/src/server/public_site.rs:4667` emits
  `html_escape(&published_model_label(published, model))` inside
  `<th scope="col" class="site-aligned-col-{index}">`, where `model` remains
  the series key used for matching.
- The tooltip breakdown at `rust/src/server/public_site.rs:4826` pushes
  `(published_model_label(published, model), group_digits(value))`, and the
  same breakdown feeds the bucket aria-label spoken description. The legend at
  `rust/src/server/public_site.rs:4993` emits
  `html_escape(&published_model_label(published, model))` in
  `<span class="site-legend-name">`, while the segment index and swatch class
  are unchanged.
- `published_model_label` at `rust/src/server/public_site.rs:980-985` is
  unchanged: it returns `models.display_name(model_id)` only when the offering
  holds the identifier, otherwise the identifier. It is display-only;
  `chart_series`, `bucket_model_value`, and `bucket_total` still match model
  ids.
- `rust/src/public_site.rs:63` carries the presentation revision. The
  implementation commit moved it from `9b9083c834348b15` to
  `dc433eca7d637d1a`; Public deployment M065 then moved it to the reviewed
  value `fe5b2e8c1ea8e4d7` when it edited `.site-nav`. On the reviewed tree
  the constant matches the normalized digest at
  `tests/tooling/test_public_page_validators.py:69-79`.
- `rust/tests/public_site_models.rs:1100` is the focused fixture
  `the_statistics_chart_labels_published_models_and_keeps_unpublished_identifiers`.
  It publishes `MODEL_A` as `Northstar Sonnet`, publishes `MODEL_B` with a
  null display name, and leaves `m064-unlisted` non-published with
  `Hidden Label`; it asserts four aligned headers, four legends, the tooltip
  line, the spoken description, and the absence of `Hidden Label`.
- The implementation commit changes no public stylesheet rule, palette, asset,
  manifest, route, query parameter, stored value, schema, configuration leaf,
  or dependency.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-test-state.XXXX) && XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_model_pages -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_window -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_benchmarks -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_markdown_pages -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1
uv run pytest tests/tooling/test_public_site_design_language.py tests/tooling/test_public_site_reference_layout.py tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_site_theme.py tests/tooling/test_public_site_appearance.py tests/tooling/test_public_site_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_model_pages.py tests/tooling/test_public_page_validators.py tests/tooling/test_public_pricing.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- Formatting, strict default Clippy, no-default check, and no-default Clippy: exit 0.
- Full isolated serial workspace suite: 137 test binaries reported `test result: ok`; 2,199 passed, 0 failed.
- Public focused targets: `public_site` 74 passed; `public_site_models` 26 passed; `public_site_model_pages` 1; `public_site_stats_leaderboard` 5; `public_site_stats_window` 5; `public_site_stats_period` 9; `public_site_stats_interaction` 9; `public_site_benchmarks` 3; `public_site_content` 17; `public_site_markdown_pages` 12; `public_member_surface` 19; `public_registration` 17 — all with 0 failed.
- Public/member presentation tooling group: 101 passed, 0 failed.
- Full tooling suite: 626 passed, 1 skipped in 134.24s.
- `validate_release_docs.py`: status pass over 7 documents.
- `git diff --check`: exit 0.

## 5. Invariant review

- A display name resolves only for an identifier in the current published
  offering; absent or non-published identifiers render their identifier
  (`rust/src/server/public_site.rs:980-985`). The published set is unchanged.
- Display strings are resolved at the four chart label points
  (`rust/src/server/public_site.rs:4667`, `:4826`, `:4993`) while
  `chart_series`, `bucket_model_value`, and `bucket_total` keep matching on
  model ids; series order, segment classes, and chart geometry are unchanged.
- Every published figure remains text in the aligned table through
  `group_digits(value)`; the fixture and the 30-row aligned tables keep the
  figures unchanged.
- No public stylesheet byte, palette colour, font, asset, script, route, query
  parameter, stored value, schema, migration, configuration leaf, or dependency
  changed.
- The script-free public surface and its content security policy stay intact, and
  the palette digest and 52-variable vocabulary stay as M061 left them.

## 6. Failure and recovery review

- A failed published-offering read keeps the existing fallback: the identifier
  is rendered, as `published_model_label` returns it when the offering is
  absent.
- Rendering stays pure: no request state, cache, migration, or persistence is
  added; restart loses nothing.
- Cancellation drops the rendered string with no cleanup; no lock is held across
  rendering.
- Contention stays the existing single SQLite gate per read; the offered set is
  loaded once by `render_stats_sections` and passed by reference, adding no
  second acquisition.

## 7. Migration and compatibility review

No migration, schema change, configuration leaf, route change, query change,
stored value change, or API response change. The change is presentation-only
and moves `PUBLIC_PRESENTATION_REVISION`, so an eligible public HTML validator
changes on the next request and a matching `If-None-Match` becomes a whole
`200`, while an unchanged revision with unchanged inputs still answers `304`;
Public deployment M060's stored-input freshness, acquisition bounds,
excluded-handler matrix, and security headers are unchanged. The public palette
digest, the 52-variable vocabulary, and every stylesheet byte are unchanged.

## 8. Security review

- No new endpoint, authority, credential path, or caller-controlled public
  parameter was introduced. The resolver reads the already-published offering
  and stored display names only.
- A non-published identifier's catalog display name is never rendered; the
  fixture asserts `Hidden Label` is absent from the page.
- No provider, account, member, prompt, raw body, or secret enters the chart
  labels; no secret appears in tests or this record.
- The public surface remains script-free under its own content security policy;
  no client program, third-party asset, or CSP relaxation was added.

## 9. Documentation and operations

- `architecture/deep-dive-dashboard.md:262-267` states that
  `published_model_label` returns a display name only for a published
  identifier, falls back to the identifier, and is read by the directory,
  model page, comparison page, statistics leaderboard, statistics daily-chart
  aligned table headers, legend, tooltip, and spoken description, and pricing
  rates, with the published set unchanged.
- `plans/implementation/public-deployment/064-public-statistics-model-label-corrective.md`,
  the public-deployment roadmap section 12 row, and `plans/registry.md` are
  updated in the same commit as this record.
- No operator command, configuration leaf, or runbook changed; the visible
  effect is that the statistics chart labels match the leaderboard.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The chart's series keys and matching still carry raw model identifiers, and the browser evidence counts one occurrence of each identifier beside 122/123 display-name occurrences. | The identifiers are not user-visible labels; they are the matching keys and segment classes the chart and aligned table require. | None for this milestone; the plan keeps model-id matching and series keys unchanged. |
| low | The browser measurement covers 390x844 and 1280x800 on the local fixture at the reviewed tree only. | No claim is made for 768/1024, real devices, contrast, or performance. | None for this milestone; the plan's measurement set is the one recorded in section 4. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 064 is closed. The statistics daily-chart aligned-table headers,
legend names, tooltip lines, and bucket aria-label descriptions now read the
display name for published models and the identifier otherwise, without changing
any figure, window, methodology sentence, disclosure boundary, route, query,
palette colour, stylesheet, script, asset, or schema. Public deployment M061's
remaining closure prerequisites are Public deployment M065 and this closed
corrective; its own closure record follows and names this milestone's closure
baseline. The public-deployment roadmap remains active for Public deployment
M008 and M010.

## 12. Registry updates

`plans/registry.md`, the public-deployment roadmap, this record, and the
implementation plan are updated in the same commit: the dependency-ready Public
deployment M064 row reads `implemented` with a closed-through note; the
public-deployment roadmap section 12 row reads `closed` with this record and a
dash blocker; the roadmap body states the closure; the registry's active
public-deployment roadmap row records the M064 closure; the recently-closed table
gains the Public deployment M064 row. No historical closure record is rewritten.
